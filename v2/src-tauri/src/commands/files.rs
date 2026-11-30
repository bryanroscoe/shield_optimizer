//! File manager — browse / download / upload / delete on the device's user
//! storage. Confined to `/sdcard` and removable drives under `/storage/<uuid>`:
//! system paths stay out of reach, which is the same foot-gun avoidance v1
//! practiced (and aTV Tools doesn't).

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use atv_optimizer_core::commands::files::{
    delete_path_with, drive_fs_type_with, drive_size_hint, fat32_refusal, find_files_with,
    list_storage_volumes_with, validate_device_path, validate_user_storage_path, FindResult,
    StorageVolume, FAT32_MAX_FILE,
};

use crate::adb::{parse_ls_output, FileEntry};

use super::AppState;

/// Single-quote a validated device path for the device-side shell.
fn quote_path(p: &str) -> String {
    format!("'{}'", p.replace('\'', r"'\''"))
}

/// `list_storage_volumes` — USB drives and SD cards the TV has mounted as
/// portable storage, so the Files tab can offer them next to `/sdcard`.
#[tauri::command]
pub async fn list_storage_volumes(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<StorageVolume>, String> {
    let adb = state.adb_snapshot().await;
    list_storage_volumes_with(adb.as_ref(), &serial).await
}

/// `list_dir` — entries of a directory in user storage, folders first.
#[tauri::command]
pub async fn list_dir(
    state: State<'_, AppState>,
    serial: String,
    path: String,
    allow_system: bool,
) -> Result<Vec<FileEntry>, String> {
    let path = validate_device_path(&path, allow_system)?;
    let adb = state.adb_snapshot().await;
    // Trailing slash matters: `/sdcard` is itself a symlink (to
    // /storage/self/primary), and `ls -lA` on a bare symlink lists the link
    // line instead of the directory contents. The slash forces dereference.
    let slashed = format!("{}/", path.trim_end_matches('/'));
    // With the shell protocol, `ls` on a missing or unreadable folder exits
    // nonzero, so the same answers arrive as an error.
    let out = adb
        .shell(&serial, &format!("ls -lA {}", quote_path(&slashed)))
        .await
        .map_err(|e| {
            let text = e.to_string();
            friendly_ls_error(&path, &text).unwrap_or_else(|| format!("ls: {text}"))
        })?;
    if out.stdout.trim().is_empty() || out.combined().contains("No such file or directory") {
        if let Some(friendly) = friendly_ls_error(&path, &out.combined()) {
            return Err(friendly);
        }
    }
    let mut entries = parse_ls_output(&out.stdout);
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

/// The Files tab's wording for a folder `ls` couldn't list.
fn friendly_ls_error(path: &str, text: &str) -> Option<String> {
    if text.contains("No such file or directory") {
        Some(format!("No such directory: {path}"))
    } else if text.contains("Permission denied") {
        Some(format!("Permission denied: {path}"))
    } else {
        None
    }
}

#[derive(Serialize)]
pub struct FileTransferResult {
    pub ok: bool,
    pub message: String,
    /// Local path of the downloaded file (pull only).
    pub local_path: Option<String>,
}

/// `pull_file` — download one file from the device into `local_dir`.
#[tauri::command]
pub async fn pull_file(
    state: State<'_, AppState>,
    serial: String,
    remote_path: String,
    local_dir: String,
    allow_system: bool,
) -> Result<FileTransferResult, String> {
    let remote = validate_device_path(&remote_path, allow_system)?;
    let dir = PathBuf::from(&local_dir);
    if !dir.is_dir() {
        return Err(format!("Not a folder: {local_dir}"));
    }
    let file_name = Path::new(&remote)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Not a file path: {remote}"))?;
    let local = dir.join(file_name);
    let local_str = local.display().to_string();

    let adb = state.adb_snapshot().await;
    // `adb pull` takes the remote path as a plain argument — no device-side
    // shell involved, so no quoting needed (spaces and specials are fine).
    adb.raw_transfer(&["-s", &serial, "pull", &remote, &local_str])
        .await
        .map_err(|e| format!("pull {remote}: {e}"))?;
    Ok(FileTransferResult {
        ok: true,
        message: format!("Downloaded {file_name} to {local_dir}."),
        local_path: Some(local_str),
    })
}

/// `push_file` — upload one local file into a device directory.
#[tauri::command]
pub async fn push_file(
    state: State<'_, AppState>,
    serial: String,
    local_path: String,
    remote_dir: String,
    allow_system: bool,
) -> Result<FileTransferResult, String> {
    let remote_dir = validate_device_path(&remote_dir, allow_system)?;
    let local = PathBuf::from(&local_path);
    if !local.is_file() {
        return Err(format!("Not a file: {local_path}"));
    }
    let file_name = local
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Unreadable file name: {local_path}"))?;
    let remote = format!("{}/{}", remote_dir.trim_end_matches('/'), file_name);

    let size = local.metadata().map(|m| m.len()).unwrap_or(0);
    let adb = state.adb_snapshot().await;
    if size >= FAT32_MAX_FILE {
        let fs = drive_fs_type_with(adb.as_ref(), &serial, &remote_dir).await;
        fat32_refusal(file_name, size, fs.as_deref())?;
    }
    adb.raw_transfer(&["-s", &serial, "push", &local_path, &remote])
        .await
        .map_err(|e| format!("push {file_name}: {e}{}", drive_size_hint(&remote, size)))?;
    Ok(FileTransferResult {
        ok: true,
        message: format!("Uploaded {file_name} to {remote_dir}."),
        local_path: None,
    })
}

/// `copy_file_to_device` — pull a file from one connected device and push it
/// to another. Both paths are confined to user storage (`/sdcard` and USB
/// drives); the file lands in `target_dir` under its original name. A temp file on this computer
/// bridges the two transfers and is cleaned up either way.
#[tauri::command]
pub async fn copy_file_to_device(
    state: State<'_, AppState>,
    source_serial: String,
    remote_path: String,
    target_serial: String,
    target_dir: String,
) -> Result<FileTransferResult, String> {
    let remote = validate_user_storage_path(&remote_path)?;
    let target_dir = validate_user_storage_path(&target_dir)?;
    if source_serial == target_serial {
        return Err("Source and target device are the same.".to_string());
    }
    let file_name = Path::new(&remote)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Not a file path: {remote}"))?
        .to_string();

    let temp_dir = private_temp_dir("atv-filecopy")
        .await
        .map_err(|e| format!("create temp dir: {e}"))?;
    let temp = temp_dir.join(sanitize_temp(&file_name));
    let temp_str = temp.display().to_string();
    let adb = state.adb_snapshot().await;

    let result = async {
        // Checked before the pull so a file the target drive can't hold isn't
        // downloaded first.
        let source_size = adb
            .shell(
                &source_serial,
                &format!("stat -c %s {}", quote_path(&remote)),
            )
            .await
            .ok()
            .and_then(|out| out.stdout.trim().parse::<u64>().ok());
        if let Some(size) = source_size.filter(|size| *size >= FAT32_MAX_FILE) {
            let fs = drive_fs_type_with(adb.as_ref(), &target_serial, &target_dir).await;
            fat32_refusal(&file_name, size, fs.as_deref())?;
        }
        adb.raw_transfer(&["-s", &source_serial, "pull", &remote, &temp_str])
            .await
            .map_err(|e| format!("pull {remote}: {e}"))?;
        let size = tokio::fs::metadata(&temp)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let dest = format!("{}/{file_name}", target_dir.trim_end_matches('/'));
        adb.raw_transfer(&["-s", &target_serial, "push", &temp_str, &dest])
            .await
            .map_err(|e| {
                format!(
                    "push to {target_serial}: {e}{}",
                    drive_size_hint(&dest, size)
                )
            })?;
        Ok::<FileTransferResult, String>(FileTransferResult {
            ok: true,
            message: format!("Copied {file_name} to {target_serial}:{target_dir}."),
            local_path: None,
        })
    }
    .await;

    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    result
}

/// A new, empty, owner-only folder in the system temp dir. `create_dir`
/// refuses an existing path, so a name planted in a shared /tmp (or a second
/// copy running at the same moment) is never written through.
pub(crate) async fn private_temp_dir(prefix: &str) -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir();
    let prefix = prefix.to_string();
    tokio::task::spawn_blocking(move || {
        let mut last = None;
        for _ in 0..16 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = base.join(format!(
                "{prefix}-{}-{nanos}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("no free temp folder name")))
    })
    .await
    .map_err(|e| std::io::Error::other(e.to_string()))?
}

/// Flatten a file name for use as a temp-file stem (avoids odd characters in
/// the host temp path; the real name is reapplied on push).
fn sanitize_temp(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `delete_path` — remove a file or directory (recursively). Confined to
/// user storage unless `allow_system` (power-user) is set; the UI confirms before
/// calling, and core's `protected_delete_reason` still blocks catastrophic
/// targets.
#[tauri::command]
pub async fn delete_path(
    state: State<'_, AppState>,
    serial: String,
    path: String,
    allow_system: bool,
) -> Result<FileTransferResult, String> {
    let adb = state.adb_snapshot().await;
    let r = delete_path_with(adb.as_ref(), &serial, &path, allow_system).await?;
    Ok(FileTransferResult {
        ok: r.ok,
        message: r.message,
        local_path: None,
    })
}

/// `find_files` — locate files matching a name pattern under one or more
/// `/sdcard` directories. Powers the app-backup finder.
#[tauri::command]
pub async fn find_files(
    state: State<'_, AppState>,
    serial: String,
    dirs: Vec<String>,
    pattern: String,
) -> Result<FindResult, String> {
    let adb = state.adb_snapshot().await;
    find_files_with(adb.as_ref(), &serial, &dirs, &pattern).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn ls_failures_read_the_same_as_an_error_or_as_output() {
        // The shell protocol turns these into a nonzero exit (an error).
        let missing =
            "adb process failed (exit code Some(1)): ls: /sdcard/Nope/: No such file or directory";
        assert_eq!(
            friendly_ls_error("/sdcard/Nope", missing).as_deref(),
            Some("No such directory: /sdcard/Nope")
        );
        let denied = "adb process failed (exit code Some(1)): ls: /data/: Permission denied";
        assert_eq!(
            friendly_ls_error("/data", denied).as_deref(),
            Some("Permission denied: /data")
        );
        assert_eq!(friendly_ls_error("/sdcard", "error: closed"), None);
    }

    #[test]
    fn quotes_single_quotes_in_paths() {
        assert_eq!(quote_path("/sdcard/it's here"), r"'/sdcard/it'\''s here'");
    }

    #[tokio::test]
    async fn each_copy_gets_its_own_new_private_folder() {
        let first = private_temp_dir("atv-filecopy-test").await.unwrap();
        let second = private_temp_dir("atv-filecopy-test").await.unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_dir(&first).unwrap().count(), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        std::fs::remove_dir(&first).unwrap();
        std::fs::remove_dir(&second).unwrap();
    }
}
