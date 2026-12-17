//! APK sideload — `adb install` against a user-picked file.

use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

use super::AppState;
use atv_optimizer_core::engine::apk_abis;
use atv_optimizer_core::engine::install_outcome::{
    combine_streams, decode_install_error, install_succeeded,
};

#[derive(Serialize)]
pub struct InstallApkResult {
    pub ok: bool,
    /// Path that was installed (or attempted).
    pub path: String,
    /// adb output from both streams — surfaces helpful errors like
    /// `INSTALL_FAILED_VERSION_DOWNGRADE` to the user.
    pub message: String,
    /// Optional decoded hint for common failure codes.
    pub hint: Option<String>,
}

/// `install_apk` — `adb -s <serial> install [-r] <path>`. The frontend uses
/// the dialog plugin to obtain a file path before calling this.
#[tauri::command]
pub async fn install_apk(
    state: State<'_, AppState>,
    serial: String,
    apk_path: String,
    reinstall: Option<bool>,
) -> Result<InstallApkResult, String> {
    install_apk_impl(state.inner(), &serial, &apk_path, reinstall).await
}

async fn install_apk_impl(
    state: &AppState,
    serial: &str,
    apk_path: &str,
    reinstall: Option<bool>,
) -> Result<InstallApkResult, String> {
    let path_buf = PathBuf::from(apk_path);
    if !path_buf.is_file() {
        return Ok(InstallApkResult {
            ok: false,
            path: apk_path.to_string(),
            message: "APK file does not exist".to_string(),
            hint: None,
        });
    }

    let adb = state.adb_snapshot().await;
    let mut args: Vec<String> = vec!["-s".into(), serial.to_string(), "install".into()];
    if reinstall.unwrap_or(true) {
        args.push("-r".into());
    }
    args.push(apk_path.to_string());
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();

    let out = install_answer(adb.raw_transfer(&args_ref).await)?;
    let combined = combine_streams(&out.stdout, &out.stderr);
    let ok = install_succeeded(out.success(), &combined);
    let hint = decode_install_error(&combined);

    Ok(InstallApkResult {
        ok,
        path: apk_path.to_string(),
        message: combined,
        hint,
    })
}

/// `install_verified_launcher_apk` — Fire OS launcher sideload path.
/// Copies the picked APK into an app-private staging file, verifies that copy's
/// package id and APK Signature Scheme v2/v3 signing certificate against the
/// pinned digest in `launchers.json`, and installs the same copy, so the file
/// can't change between the check and the install. The copy is deleted
/// afterwards. On any mismatch, nothing is installed.
#[tauri::command]
pub async fn install_verified_launcher_apk(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    apk_path: String,
) -> Result<InstallApkResult, String> {
    install_verified_launcher_apk_impl(state.inner(), &serial, &package, &apk_path).await
}

/// Remove stale `launcher-*.apk` / `installed-verify-*.apk` files left behind
/// in `data_dir/sideload-staging` after an abnormal exit. Symlinks are never
/// followed. Called once at desktop startup.
pub fn clean_sideload_staging_at_startup(data_dir: &std::path::Path) -> usize {
    let staging = data_dir.join("sideload-staging");
    let Ok(entries) = std::fs::read_dir(&staging) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(|name| {
                (name.starts_with("launcher-")
                    || name.starts_with("installed-verify-")
                    || name.starts_with("companion-"))
                    && name.ends_with(".apk")
            })
        })
        .filter(|entry| std::fs::symlink_metadata(entry.path()).is_ok_and(|m| m.is_file()))
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .count()
}

pub async fn install_verified_launcher_apk_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    apk_path: &str,
) -> Result<InstallApkResult, String> {
    use atv_optimizer_core::commands::launcher::MAX_LAUNCHER_APK_BYTES;
    use std::io::Read;

    let refused = |message: String| {
        Ok(InstallApkResult {
            ok: false,
            path: apk_path.to_string(),
            message,
            hint: None,
        })
    };
    let source = PathBuf::from(apk_path);
    if !source.is_file() {
        return refused("APK file does not exist. Nothing was installed.".to_string());
    }

    let staging_dir = state.data_dir.join("sideload-staging");
    let verify_pkg = package.to_string();
    let staged = tokio::task::spawn_blocking(move || {
        let mut picked = std::fs::File::open(&source)
            .map_err(|e| format!("Couldn't read the APK: {e}. Nothing was installed."))?;
        let source_len = picked
            .metadata()
            .map_err(|e| format!("Couldn't read the APK metadata: {e}. Nothing was installed."))?
            .len();
        if source_len > MAX_LAUNCHER_APK_BYTES {
            return Err(
                "The picked file is larger than the 512 MiB launcher APK limit. Nothing was installed."
                    .into(),
            );
        }
        std::fs::create_dir_all(&staging_dir)
            .map_err(|e| format!("Couldn't prepare a private copy of the APK: {e}"))?;
        let mut staged = tempfile::Builder::new()
            .prefix("launcher-")
            .suffix(".apk")
            .tempfile_in(&staging_dir)
            .map_err(|e| format!("Couldn't prepare a private copy of the APK: {e}"))?;
        let mut limited = (&mut picked).take(MAX_LAUNCHER_APK_BYTES + 1);
        let copied = std::io::copy(&mut limited, staged.as_file_mut())
            .map_err(|e| format!("Couldn't copy the APK: {e}. Nothing was installed."))?;
        if copied > MAX_LAUNCHER_APK_BYTES {
            return Err(
                "The picked file is larger than the 512 MiB launcher APK limit. Nothing was installed."
                    .into(),
            );
        }
        staged
            .as_file_mut()
            .sync_all()
            .map_err(|e| format!("Couldn't copy the APK: {e}. Nothing was installed."))?;
        let verified = atv_optimizer_core::commands::launcher::verify_catalog_launcher_apk(
            staged.path(),
            &verify_pkg,
        );
        Ok::<_, String>((staged, verified))
    })
    .await
    .map_err(|e| format!("APK verification task failed: {e}"))?;

    let (staged, verified) = match staged {
        Ok(pair) => pair,
        Err(reason) => return refused(reason),
    };
    if let Err(reason) = verified {
        return refused(reason);
    }

    let staged_path = staged.path().to_string_lossy().into_owned();
    let mut result = install_apk_impl(state, serial, &staged_path, Some(true)).await;
    if let Ok(r) = result.as_mut() {
        r.path = apk_path.to_string();
    }
    // `staged` is deleted when it drops here.
    drop(staged);
    result
}

/// `install_companion_apk` — one-tap "Install companion on this TV" push on desktop.
/// Stages a private bounded copy of the picked APK (TOCTOU-safe), verifies its
/// full-file SHA-256 (when provided) and confirms `AndroidManifest.xml` declares
/// `com.atvoptimizer.mobile`, installs via the existing `adb install -r` pipeline,
/// and optionally launches the companion on the TV.
#[tauri::command]
pub async fn install_companion_apk(
    state: State<'_, AppState>,
    serial: String,
    apk_path: String,
    expected_sha256: Option<String>,
    launch_after: Option<bool>,
) -> Result<atv_optimizer_core::commands::tv_companion::CompanionInstallResult, String> {
    install_companion_apk_impl(
        state.inner(),
        &serial,
        &apk_path,
        expected_sha256.as_deref(),
        launch_after.unwrap_or(true),
    )
    .await
}

pub async fn install_companion_apk_impl(
    state: &AppState,
    serial: &str,
    apk_path: &str,
    expected_sha256: Option<&str>,
    launch_after: bool,
) -> Result<atv_optimizer_core::commands::tv_companion::CompanionInstallResult, String> {
    use atv_optimizer_core::commands::tv_companion::{
        launch_companion_on_tv_impl, verify_companion_apk_file, CompanionInstallResult,
    };
    use atv_optimizer_core::engine::tv_companion::{COMPANION_PACKAGE_ID, MAX_COMPANION_APK_BYTES};
    use std::io::Read;

    let refused = |message: String| {
        Ok(CompanionInstallResult {
            ok: false,
            installed: false,
            launched: false,
            package_id: COMPANION_PACKAGE_ID.into(),
            sha256: None,
            message,
            hint: None,
            launch_message: None,
        })
    };

    let source = PathBuf::from(apk_path);
    if !source.is_file() {
        return refused("Companion APK file does not exist. Nothing was installed.".into());
    }

    let staging_dir = state.data_dir.join("sideload-staging");
    let expected = expected_sha256.map(str::to_string);
    let staged = tokio::task::spawn_blocking(move || {
        let mut picked = std::fs::File::open(&source)
            .map_err(|e| format!("Couldn't read the companion APK: {e}. Nothing was installed."))?;
        let source_len = picked
            .metadata()
            .map_err(|e| format!("Couldn't read companion APK metadata: {e}. Nothing was installed."))?
            .len();
        if source_len > MAX_COMPANION_APK_BYTES {
            return Err(
                "The picked file is larger than the 512 MiB companion APK limit. Nothing was installed."
                    .into(),
            );
        }
        std::fs::create_dir_all(&staging_dir)
            .map_err(|e| format!("Couldn't prepare a private copy of the APK: {e}"))?;
        let mut staged = tempfile::Builder::new()
            .prefix("companion-")
            .suffix(".apk")
            .tempfile_in(&staging_dir)
            .map_err(|e| format!("Couldn't prepare a private copy of the APK: {e}"))?;
        let mut limited = (&mut picked).take(MAX_COMPANION_APK_BYTES + 1);
        let copied = std::io::copy(&mut limited, staged.as_file_mut())
            .map_err(|e| format!("Couldn't copy the companion APK: {e}. Nothing was installed."))?;
        if copied > MAX_COMPANION_APK_BYTES {
            return Err(
                "The picked file is larger than the 512 MiB companion APK limit. Nothing was installed."
                    .into(),
            );
        }
        staged
            .as_file_mut()
            .sync_all()
            .map_err(|e| format!("Couldn't copy the companion APK: {e}. Nothing was installed."))?;
        let verified = verify_companion_apk_file(staged.path(), expected.as_deref())?;
        Ok::<_, String>((staged, verified))
    })
    .await
    .map_err(|e| format!("Companion APK verification failed: {e}"))?;

    let (staged, verified) = match staged {
        Ok(pair) => pair,
        Err(reason) => return refused(reason),
    };

    let staged_path = staged.path().to_string_lossy().into_owned();
    let install_res = install_apk_impl(state, serial, &staged_path, Some(true)).await?;
    drop(staged);

    if !install_res.ok {
        return Ok(CompanionInstallResult {
            ok: false,
            installed: false,
            launched: false,
            package_id: verified.package_id,
            sha256: Some(verified.sha256),
            message: install_res.message,
            hint: install_res.hint,
            launch_message: None,
        });
    }

    let (launched, launch_message) = if launch_after {
        match launch_companion_on_tv_impl(state, serial).await {
            Ok(res) => (res.ok, Some(res.message)),
            Err(err) => (false, Some(err)),
        }
    } else {
        (false, None)
    };

    Ok(CompanionInstallResult {
        ok: true,
        installed: true,
        launched,
        package_id: verified.package_id,
        sha256: Some(verified.sha256),
        message: if launched {
            "Installed and opened ATV Optimizer on this TV.".into()
        } else {
            "Installed ATV Optimizer on this TV.".into()
        },
        hint: None,
        launch_message,
    })
}

/// Real `adb install` exits 1 on `Failure [INSTALL_FAILED_*]`, and both
/// drivers report that as `NonZeroExit`. It is the install's answer, so it
/// becomes a failed output the hint decoder reads, not a bare error.
pub(super) fn install_answer(
    result: crate::adb::AdbResult<crate::adb::AdbOutput>,
) -> Result<crate::adb::AdbOutput, String> {
    match result {
        Ok(out) => Ok(out),
        Err(crate::adb::AdbError::NonZeroExit { code, stderr }) => Ok(crate::adb::AdbOutput {
            stdout: String::new(),
            stderr,
            exit_code: code.or(Some(1)),
        }),
        Err(e) => Err(format!("adb install: {e}")),
    }
}

#[derive(Serialize)]
pub struct DiscoveredApk {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    /// Package id read from the APK's AndroidManifest.xml, when decodable.
    /// Lets the UI flag APKs that are already installed on the device.
    pub package: Option<String>,
}

/// Read the `package` attribute from an APK's binary `AndroidManifest.xml`.
/// Returns `None` if the file isn't a readable APK or the manifest can't be
/// decoded — best-effort; the install flow doesn't depend on it.
fn read_apk_package_id(apk_path: &std::path::Path) -> Option<String> {
    let file = std::fs::File::open(apk_path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let bytes = read_capped(zip.by_name("AndroidManifest.xml").ok()?)?;
    let doc = axmldecoder::parse(&bytes).ok()?;
    if let Some(axmldecoder::Node::Element(root)) = doc.get_root() {
        if root.get_tag() == "manifest" {
            // The manifest is attacker-controlled, and this id is later
            // interpolated into a device-side shell command (`pm list
            // packages <id>`) before the user has confirmed anything. An id
            // that is not a well-formed package name is treated as unreadable.
            return trusted_package_id(root.get_attributes().get("package").cloned());
        }
    }
    None
}

/// Real manifests are tens of KB; the APK is untrusted, so a "manifest" that
/// inflates to gigabytes is treated as unreadable rather than buffered.
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

fn read_capped(reader: impl std::io::Read) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(reader, MAX_MANIFEST_BYTES + 1),
        &mut bytes,
    )
    .ok()?;
    (bytes.len() as u64 <= MAX_MANIFEST_BYTES).then_some(bytes)
}

fn is_apk_file_name(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))
}

fn trusted_package_id(raw: Option<String>) -> Option<String> {
    raw.filter(|pkg| atv_optimizer_core::engine::is_valid_package_name(pkg))
}

/// What an APK claims about itself, read locally before anything is installed.
///
/// Every field is best-effort: an APK whose manifest will not decode still
/// reports its name and size, and the UI says the rest is unknown rather than
/// guessing. Nothing here is a signature check — it answers "what is this and
/// will it run here", not "is it trustworthy".
#[derive(Serialize)]
pub struct ApkInspection {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub package: Option<String>,
    /// ABIs the APK ships native code for, from its `lib/<abi>/` entries.
    /// Empty means no native libraries at all, which runs anywhere.
    pub abis: Vec<String>,
    /// ABIs the device reports (`ro.product.cpu.abilist`), when we could ask.
    pub device_abis: Vec<String>,
    /// `Some(false)` only when the APK ships native code and none of it matches
    /// the device. `None` means we could not read one side or the other, and
    /// the UI must not claim a mismatch it did not establish.
    pub abi_compatible: Option<bool>,
    /// True when the device already reports this package installed.
    /// `None` when the TV could not answer; unreadable is not "absent".
    pub already_installed: Option<bool>,
}

/// Read the `lib/<abi>/` prefixes an APK ships native code for.
fn read_apk_abis(apk_path: &std::path::Path) -> Vec<String> {
    let Ok(file) = std::fs::File::open(apk_path) else {
        return Vec::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    let mut abis: Vec<String> = Vec::new();
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index(i) else { continue };
        let name = entry.name();
        let Some(rest) = name.strip_prefix("lib/") else {
            continue;
        };
        let Some((abi, _)) = rest.split_once('/') else {
            continue;
        };
        if !abi.is_empty() && !abis.iter().any(|a| a == abi) {
            abis.push(abi.to_string());
        }
    }
    abis.sort();
    abis
}

/// `inspect_apk` — read what an APK is before installing it.
///
/// Exists because a drag-and-drop install has no file picker to read the name
/// out of: without this the user learns what they installed from the result
/// message, which is far too late. Pure reads — this never touches the device
/// beyond two `getprop`/`pm` queries.
#[tauri::command]
pub async fn inspect_apk(
    state: State<'_, AppState>,
    serial: String,
    path: String,
) -> Result<ApkInspection, String> {
    let apk = PathBuf::from(&path);
    let metadata = tokio::fs::metadata(&apk)
        .await
        .map_err(|e| format!("{path}: {e}"))?;
    if !metadata.is_file() {
        return Err(format!("{path} is not a file"));
    }
    let name = apk
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let (package, abis) = {
        let apk = apk.clone();
        tokio::task::spawn_blocking(move || (read_apk_package_id(&apk), read_apk_abis(&apk)))
            .await
            .map_err(|e| format!("read {path}: {e}"))?
    };

    let adb = state.adb_snapshot().await;
    let device_abis: Vec<String> = match adb.shell(&serial, "getprop ro.product.cpu.abilist").await
    {
        Ok(out) => apk_abis::parse_abilist(&out.stdout),
        Err(_) => Vec::new(),
    };

    // Only claim a mismatch when both sides are known AND the APK actually
    // ships native code. An APK with no `lib/` runs on any ABI.
    let abi_compatible = apk_abis::abi_compatible(&abis, &device_abis);

    let already_installed = match &package {
        Some(pkg) => match adb.shell(&serial, &format!("pm list packages {pkg}")).await {
            // A pm "Failure"/"Exception" can still exit zero; that is an
            // unread answer, not proof the package is absent.
            Ok(out) if out.shell_reported_failure() => None,
            Ok(out) => Some(
                out.stdout
                    .lines()
                    .any(|line| line.trim() == format!("package:{pkg}")),
            ),
            Err(_) => None,
        },
        None => None,
    };

    Ok(ApkInspection {
        path,
        name,
        size_bytes: metadata.len(),
        package,
        abis,
        device_abis,
        abi_compatible,
        already_installed,
    })
}

/// `list_apks_in_folder` — scan `folder` for `.apk` files. Used by the
/// Install APK UI to surface a "pick from these" list without the user
/// re-navigating the file picker. Mirrors v1's auto-discovery of `./apks/`.
///
/// Returns up to 50 entries; deeper recursion intentionally avoided.
#[tauri::command]
pub async fn list_apks_in_folder(folder: String) -> Result<Vec<DiscoveredApk>, String> {
    let dir = PathBuf::from(&folder);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut read = tokio::fs::read_dir(&dir)
        .await
        .map_err(|e| format!("read_dir {folder}: {e}"))?;
    while let Some(entry) = read.next_entry().await.transpose() {
        let entry = entry.map_err(|e| format!("read_dir entry: {e}"))?;
        let path = entry.path();
        if !is_apk_file_name(&path) {
            continue;
        }
        let metadata = match entry.metadata().await {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !metadata.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let package = {
            let path = path.clone();
            tokio::task::spawn_blocking(move || read_apk_package_id(&path))
                .await
                .ok()
                .flatten()
        };
        out.push(DiscoveredApk {
            path: path.display().to_string(),
            name,
            size_bytes: metadata.len(),
            package,
        });
        if out.len() >= 50 {
            break;
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::trusted_package_id;
    use std::io::Read;

    #[test]
    fn the_apk_extension_is_matched_in_any_case() {
        for name in ["a.apk", "B.APK", "c.Apk"] {
            assert!(
                super::is_apk_file_name(std::path::Path::new(name)),
                "{name}"
            );
        }
        for name in ["a.apks", "apk", "a.apk.zip", "a"] {
            assert!(
                !super::is_apk_file_name(std::path::Path::new(name)),
                "{name}"
            );
        }
    }

    #[test]
    fn an_oversized_manifest_is_unreadable_not_buffered() {
        let limit = super::MAX_MANIFEST_BYTES as usize;
        assert_eq!(
            super::read_capped(std::io::repeat(0).take(limit as u64 + 1)),
            None
        );
        assert_eq!(
            super::read_capped(&vec![7u8; limit][..]).map(|b| b.len()),
            Some(limit)
        );
    }

    #[test]
    fn a_manifest_package_id_with_shell_syntax_is_treated_as_unreadable() {
        let hostile = "com.example.app; pm disable-user --user 0 com.android.systemui";
        assert_eq!(trusted_package_id(Some(hostile.to_string())), None);
        assert_eq!(
            trusted_package_id(Some("com.example.app$(reboot)".into())),
            None
        );
        assert_eq!(
            trusted_package_id(Some("org.smarttube.stable".into())),
            Some("org.smarttube.stable".to_string())
        );
        assert_eq!(trusted_package_id(None), None);
    }

    enum Reply {
        Output(crate::adb::AdbOutput),
        Error(String),
        NonZero(String),
    }

    type InstallCalls = std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>;

    struct InstallMock {
        reply: Reply,
        calls: InstallCalls,
    }

    #[async_trait::async_trait]
    impl crate::adb::AdbDriver for InstallMock {
        async fn raw(&self, _: &[&str]) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            panic!("install must use the existing transfer wrapper, not raw commands")
        }
        async fn shell(&self, _: &str, _: &str) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            panic!("install must not replay through shell")
        }
        async fn raw_transfer(
            &self,
            args: &[&str],
        ) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            self.calls
                .lock()
                .unwrap()
                .push(args.iter().map(|arg| arg.to_string()).collect());
            match &self.reply {
                Reply::Output(output) => Ok(output.clone()),
                Reply::Error(message) => Err(crate::adb::AdbError::Transport(message.clone())),
                Reply::NonZero(stderr) => Err(crate::adb::AdbError::NonZeroExit {
                    code: Some(1),
                    stderr: stderr.clone(),
                }),
            }
        }
    }

    fn mock_state(reply: Reply) -> (super::AppState, InstallCalls) {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let driver = InstallMock {
            reply,
            calls: calls.clone(),
        };
        let state = super::AppState::new(
            std::sync::Arc::new(driver),
            crate::engine::AppListBundle::default(),
            std::path::PathBuf::from("unused-mock-snapshots"),
        );
        (state, calls)
    }

    fn result(stdout: &str, stderr: &str, exit_code: Option<i32>) -> Reply {
        Reply::Output(crate::adb::AdbOutput {
            stdout: stdout.into(),
            stderr: stderr.into(),
            exit_code,
        })
    }

    fn save_install_fixture(filename: &str, value: &impl serde::Serialize) {
        if let Ok(directory) = std::env::var("NATIVE_INSTALL_RESULT_EVIDENCE") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(
                directory.join(filename),
                serde_json::to_vec_pretty(value).unwrap(),
            )
            .unwrap();
        }
    }

    #[tokio::test]
    async fn install_apk_preserves_replace_flag_and_single_transfer_attempt() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("simulated input.apk");
        std::fs::write(&file, b"simulation marker, not an executable APK").unwrap();
        let path = file.to_str().unwrap();
        for (replace, flag) in [(None, true), (Some(true), true), (Some(false), false)] {
            let (state, calls) = mock_state(result("Success\n", "", Some(0)));
            let installed = super::install_apk_impl(&state, "mock-tv", path, replace)
                .await
                .unwrap();
            assert!(installed.ok);
            assert_eq!(installed.path, path);
            let mut expected = vec!["-s", "mock-tv", "install"];
            if flag {
                expected.push("-r");
            }
            expected.push(path);
            assert_eq!(*calls.lock().unwrap(), vec![expected]);
            if replace.is_none() {
                save_install_fixture("success-result.json", &installed);
            }
        }
    }

    #[tokio::test]
    async fn install_apk_requires_authoritative_success_without_contradictory_failure() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("simulated.apk");
        std::fs::write(&file, b"simulation only, not an executable APK").unwrap();
        let cases = [
            ("Performing Streamed Install\nSuccess\n", "", Some(0), true),
            ("", "Success\n", Some(0), true),
            (
                "failure-demo.apk: 1 file pushed\nSuccess",
                "",
                Some(0),
                true,
            ),
            ("Successfully streamed bytes", "", Some(0), false),
            ("Not Success", "", Some(0), false),
            (
                "Success",
                "Failure [INSTALL_FAILED_VERSION_DOWNGRADE]",
                Some(0),
                false,
            ),
            (
                "Success\nFailure [INSTALL_FAILED_INVALID_APK]",
                "",
                Some(0),
                false,
            ),
            ("Success", "Error: install rejected", Some(0), false),
            (
                "Success",
                "adb: error: installation refused",
                Some(0),
                false,
            ),
            ("Success", "", Some(1), false),
            ("Success", "", None, false),
            ("", "", Some(0), false),
        ];
        let mut fixtures = Vec::new();
        for (index, (stdout, stderr, exit, expected)) in cases.into_iter().enumerate() {
            let (state, calls) = mock_state(result(stdout, stderr, exit));
            let installed =
                super::install_apk_impl(&state, "mock-tv", file.to_str().unwrap(), None)
                    .await
                    .unwrap();
            assert_eq!(
                installed.ok, expected,
                "stdout={stdout:?}, stderr={stderr:?}, exit={exit:?}"
            );
            assert_eq!(calls.lock().unwrap().len(), 1);
            if !stdout.is_empty() {
                assert!(installed.message.contains(stdout));
            }
            if !stderr.is_empty() {
                assert!(installed.message.contains(stderr));
            }
            if stderr.contains("INSTALL_FAILED_VERSION_DOWNGRADE") {
                assert!(installed.hint.as_deref().unwrap().contains("newer"));
            } else if stdout.contains("INSTALL_FAILED_INVALID_APK") {
                assert!(installed.hint.as_deref().unwrap().contains("corrupt"));
            } else {
                assert!(
                    installed.hint.is_none(),
                    "only known failure codes provide a backend hint"
                );
            }
            fixtures.push(serde_json::json!({ "case_index": index, "stdout": stdout, "stderr": stderr, "exit_code": exit, "result": &installed }));
        }
        save_install_fixture("command-results.json", &fixtures);
    }

    #[tokio::test]
    async fn native_indeterminate_install_error_is_preserved_without_replay() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("simulated.apk");
        std::fs::write(&file, b"simulation only").unwrap();
        let unknown = "Installation outcome unknown; verify installed apps before retrying. Commit response was lost. Success";
        let (state, calls) = mock_state(Reply::Error(unknown.into()));
        let error = super::install_apk_impl(&state, "mock-tv", file.to_str().unwrap(), Some(false))
            .await
            .err()
            .unwrap();
        assert!(error.contains(unknown));
        assert_eq!(calls.lock().unwrap().len(), 1);
        save_install_fixture(
            "unknown-result.json",
            &serde_json::json!({ "error": error }),
        );
    }

    #[tokio::test]
    async fn native_install_rejection_preserves_actionable_code_without_replay() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("simulated.apk");
        std::fs::write(&file, b"simulation only").unwrap();
        let rejected = "APK installation rejected: Failure [INSTALL_FAILED_VERSION_DOWNGRADE]";
        let (state, calls) = mock_state(Reply::Error(rejected.into()));
        let error = super::install_apk_impl(&state, "mock-tv", file.to_str().unwrap(), Some(false))
            .await
            .err()
            .unwrap();
        assert!(error.contains(rejected));
        assert_eq!(calls.lock().unwrap().len(), 1);
        save_install_fixture(
            "rejected-error.json",
            &serde_json::json!({ "error": error }),
        );
    }

    /// The subprocess driver and the built-in engine both turn adb's exit 1
    /// on `Failure [...]` into `NonZeroExit`; the user still gets a decoded
    /// `ok: false` result rather than a raw error.
    #[tokio::test]
    async fn a_nonzero_install_exit_is_a_decoded_failed_result() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("simulated.apk");
        std::fs::write(&file, b"simulation only").unwrap();
        let refusal =
            "adb: failed to install simulated.apk: Failure [INSTALL_FAILED_VERSION_DOWNGRADE]";
        let (state, calls) = mock_state(Reply::NonZero(refusal.into()));
        let installed = super::install_apk_impl(&state, "mock-tv", file.to_str().unwrap(), None)
            .await
            .expect("an install refusal is a result, not an error");
        assert!(!installed.ok);
        assert!(installed.message.contains(refusal));
        assert!(installed.hint.as_deref().unwrap().contains("newer"));
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn only_a_nonzero_exit_becomes_an_install_answer() {
        let answer = super::install_answer(Err(crate::adb::AdbError::NonZeroExit {
            code: None,
            stderr: "Failure [INSTALL_FAILED_INVALID_APK]".into(),
        }))
        .unwrap();
        assert!(!answer.success());
        assert_eq!(answer.stderr, "Failure [INSTALL_FAILED_INVALID_APK]");
        let transport = super::install_answer(Err(crate::adb::AdbError::Transport(
            "connection reset".into(),
        )))
        .unwrap_err();
        assert!(transport.contains("connection reset"));
    }

    #[tokio::test]
    async fn missing_install_file_never_calls_the_driver() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("absent.apk");
        let (state, calls) = mock_state(result("Success", "", Some(0)));
        let installed = super::install_apk_impl(&state, "mock-tv", file.to_str().unwrap(), None)
            .await
            .unwrap();
        assert!(!installed.ok);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn verified_launcher_apk_refuses_invalid_or_unpinned_apk_without_calling_adb() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("bogus.apk");
        std::fs::write(&file, b"not a valid apk").unwrap();
        let (mut state, calls) = mock_state(result("Success", "", Some(0)));
        state.data_dir = temp.path().join("data");
        let res = super::install_verified_launcher_apk_impl(
            &state,
            "mock-tv",
            "com.spocky.projengmenu",
            file.to_str().unwrap(),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            res.message.contains("not a readable APK"),
            "{}",
            res.message
        );
        assert!(
            calls.lock().unwrap().is_empty(),
            "refused APK must never reach adb install"
        );
        // The private copy is gone afterwards.
        let staging = state.data_dir.join("sideload-staging");
        let left = std::fs::read_dir(&staging).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0, "staged APK copy must be deleted");
    }

    #[test]
    fn startup_cleanup_sweeps_stale_staging_apks_and_leaves_other_files_alone() {
        let temp = tempfile::tempdir().unwrap();
        let staging = temp.path().join("sideload-staging");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("launcher-abc.apk"), b"stale").unwrap();
        std::fs::write(staging.join("installed-verify-xyz.apk"), b"stale").unwrap();
        std::fs::write(staging.join("keep-me.txt"), b"other").unwrap();

        let removed = super::clean_sideload_staging_at_startup(temp.path());
        assert_eq!(removed, 2);
        assert!(!staging.join("launcher-abc.apk").exists());
        assert!(!staging.join("installed-verify-xyz.apk").exists());
        assert!(staging.join("keep-me.txt").exists());
    }
}
