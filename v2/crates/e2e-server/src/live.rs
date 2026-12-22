//! Live mode: the same server and UI, against one real TV instead of the simulator.
//!
//! The TV is pinned to one address and one hardware serial. [`LiveGuard`]
//! sits in front of the built-in engine and refuses every call that names
//! another transport and, unless the TV was enrolled for writes, every
//! command that isn't on the read list. A refusal is kept and fails the run,
//! so an unreviewed command never reaches somebody's TV unnoticed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use atv_optimizer_core::adb::sim::replay;
use atv_optimizer_core::adb::{
    AdbDeviceBinding, AdbDriver, AdbError, AdbOutput, AdbOwnedService, AdbResult,
    ApprovalRequestOutcome, BoundedShellOutput,
};
use atv_optimizer_lib::adb::direct::DirectNetworkAdb;
use serde_json::{json, Value};

const APPROVAL_WAIT: Duration = Duration::from_secs(10 * 60);

pub struct LiveTv {
    pub address: String,
    pub serial: String,
    pub model: String,
}

/// Connect with `key`, never offering it, and read who answered.
pub async fn connect(driver: &DirectNetworkAdb, address: &str) -> Result<LiveTv, String> {
    driver
        .raw(&["connect", address])
        .await
        .map_err(|e| e.to_string())?;
    let read = |prop: &'static str| async move {
        driver
            .shell(address, &format!("getprop {prop}"))
            .await
            .map(|o| o.stdout.trim().to_string())
            .map_err(|e| format!("{address} is not usable with the test key: {e}"))
    };
    let serial = read("ro.serialno").await?;
    if serial.is_empty() {
        return Err(format!("{address} reports no hardware serial"));
    }
    Ok(LiveTv {
        address: address.to_string(),
        serial,
        model: read("ro.product.model").await?,
    })
}

/// `e2e_server enroll <ip:port> --key <pem> [--ask]`: prints the TV's serial
/// and model as JSON. Only `--ask` may show the "Allow debugging?" prompt.
pub async fn enroll(address: &str, key: &Path, ask: bool) -> Result<Value, String> {
    if !key.exists() {
        create_key(key)?;
    }
    let driver = DirectNetworkAdb::new(key.to_path_buf());
    if ask {
        wait_for_approval(&driver, address).await?;
    }
    let tv = connect(&driver, address).await?;
    Ok(json!({"address": tv.address, "serial": tv.serial, "model": tv.model}))
}

fn create_key(path: &Path) -> Result<(), String> {
    let root = path.parent().ok_or("the key path has no folder")?;
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let made = atv_optimizer_lib::adb::identity::ensure_app_identity(root)?;
    std::fs::rename(&made, path).map_err(|e| e.to_string())?;
    // `ensure_app_identity` made this folder for the key that just moved out.
    let _ = made.parent().map(std::fs::remove_dir);
    Ok(())
}

async fn wait_for_approval(driver: &DirectNetworkAdb, address: &str) -> Result<(), String> {
    match driver
        .request_approval(address)
        .await
        .map_err(|e| e.to_string())?
    {
        ApprovalRequestOutcome::Ready => return Ok(()),
        ApprovalRequestOutcome::Waiting => {}
        other => return Err(format!("the TV did not allow the test key ({other:?})")),
    }
    eprintln!("Choose Always allow on the TV at {address} (waiting up to 10 minutes).");
    let started = Instant::now();
    while started.elapsed() < APPROVAL_WAIT {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let progress = driver.scan_connection_progress().await;
        if !progress.requesting.iter().any(|a| a == address) {
            return Ok(());
        }
    }
    Err("nobody allowed the test key within 10 minutes".into())
}

pub struct LiveGuard {
    inner: DirectNetworkAdb,
    address: String,
    writes: bool,
    refused: Mutex<Vec<String>>,
}

impl LiveGuard {
    pub fn new(inner: DirectNetworkAdb, address: String, writes: bool) -> Arc<Self> {
        Arc::new(Self {
            inner,
            address,
            writes,
            refused: Mutex::new(Vec::new()),
        })
    }

    pub fn refused(&self) -> Vec<String> {
        self.refused.lock().unwrap().clone()
    }

    pub fn clear_refused(&self) {
        self.refused.lock().unwrap().clear();
    }

    fn check(&self, args: &[&str]) -> AdbResult<()> {
        if permitted(&self.address, self.writes, args) {
            return Ok(());
        }
        let call = args.join(" ");
        self.refused.lock().unwrap().push(call.clone());
        // The error reaches the session file, which never holds expert-shell text.
        Err(AdbError::Transport(
            "the live guard refused a command".into(),
        ))
    }
}

fn permitted(address: &str, writes: bool, args: &[&str]) -> bool {
    match args {
        ["devices", ..] | ["version"] => true,
        ["-s", key, "shell", command] => *key == address && (writes || reads_only(command)),
        ["-s", key, "get-state"] | ["-s", key, "exec-out", "screencap", "-p"] => *key == address,
        ["-s", key, ..] => *key == address && writes,
        _ => false,
    }
}

/// `replay::is_read_command` names the read commands; this also refuses the
/// shell syntax and arguments that turn one of them into a write.
fn reads_only(command: &str) -> bool {
    const FIND_ACTIONS: &[&str] = &["-delete", "-exec", "-ok", "-fprint", "-fls"];
    let quiet = command
        .replace("2>/dev/null", "")
        .replace(">/dev/null", "")
        .replace("2>&1", "");
    !quiet.contains(['>', '`', '\n'])
        && replay::is_read_command(&quiet)
        && quiet.split([';', '|', '&', '(', ')']).all(|simple| {
            let words: Vec<&str> = simple.split_whitespace().collect();
            match words.split_first() {
                Some((&"dumpsys", args)) => dump_only(args),
                Some((&"find", args)) => !args
                    .iter()
                    .any(|a| FIND_ACTIONS.iter().any(|action| a.starts_with(action))),
                _ => true,
            }
        })
}

/// Many services take dump options that change them (`batterystats --reset`,
/// `battery unplug`), so only the dumps the app itself asks for are reads.
fn dump_only(args: &[&str]) -> bool {
    match args {
        ["alarm"
        | "audio"
        | "diskstats"
        | "display"
        | "dropbox"
        | "hardware_properties"
        | "jobscheduler"
        | "meminfo"
        | "procstats"
        | "thermalservice"
        | "usagestats"
        | "webviewupdate"
        | "wifi"]
        | ["activity", "activities" | "settings"]
        | ["dropbox", "--print"]
        | ["procstats", "--hours", "3"] => true,
        ["dropbox", "--print", tag] => !tag.starts_with('-'),
        ["package" | "meminfo", package] => !package.starts_with('-') && package.contains('.'),
        _ => false,
    }
}

#[async_trait]
impl AdbDriver for LiveGuard {
    fn operation_leases(&self) -> Option<Arc<atv_optimizer_core::adb::Leases>> {
        self.inner.operation_leases()
    }

    fn uses_host_server(&self) -> bool {
        false
    }

    async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        self.check(args)?;
        self.inner.raw(args).await
    }

    async fn raw_transfer(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        self.check(args)?;
        self.inner.raw_transfer(args).await
    }

    async fn upload_file(
        &self,
        serial: &str,
        expected_hardware_id: &str,
        local: &Path,
        target: &str,
        expected_size: u64,
        overwrite: bool,
    ) -> AdbResult<atv_optimizer_core::adb::upload::UploadResult> {
        self.check(&["-s", serial, "push", target])?;
        self.inner
            .upload_file(
                serial,
                expected_hardware_id,
                local,
                target,
                expected_size,
                overwrite,
            )
            .await
    }

    async fn pull_limited(
        &self,
        serial: &str,
        remote: &str,
        local: &Path,
        max_bytes: u64,
    ) -> AdbResult<()> {
        self.check(&["-s", serial, "pull", remote])?;
        self.inner
            .pull_limited(serial, remote, local, max_bytes)
            .await
    }

    async fn shell(&self, serial: &str, command: &str) -> AdbResult<AdbOutput> {
        self.check(&["-s", serial, "shell", command])?;
        self.inner.shell(serial, command).await
    }

    async fn shell_bounded(&self, serial: &str, command: &str) -> AdbResult<BoundedShellOutput> {
        self.check(&["-s", serial, "shell", command])?;
        self.inner.shell_bounded(serial, command).await
    }

    async fn raw_bytes(&self, args: &[&str]) -> AdbResult<Vec<u8>> {
        self.check(args)?;
        self.inner.raw_bytes(args).await
    }

    async fn device_binding(&self, serial: &str) -> AdbResult<AdbDeviceBinding> {
        self.check(&["-s", serial, "get-state"])?;
        self.inner.device_binding(serial).await
    }

    async fn open_bound_device_service(
        &self,
        binding: &AdbDeviceBinding,
        service: &str,
        lifetime: Duration,
    ) -> AdbResult<AdbOwnedService> {
        self.check(&["-s", &binding.serial, "service", service])?;
        self.inner
            .open_bound_device_service(binding, service, lifetime)
            .await
    }
}

/// The live options on the command line, when `--live` was given.
pub struct Options {
    pub address: String,
    pub key: PathBuf,
    pub serial: String,
    pub writes: bool,
}

pub async fn start(options: Options) -> Result<(Arc<LiveGuard>, LiveTv), String> {
    let driver = DirectNetworkAdb::new(options.key);
    let tv = connect(&driver, &options.address).await?;
    if tv.serial != options.serial {
        return Err(format!(
            "{} is a different TV than the one enrolled; nothing was run. Enroll it again.",
            options.address
        ));
    }
    Ok((LiveGuard::new(driver, options.address, options.writes), tv))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TV: &str = "192.0.2.1:5555";

    fn shell(writes: bool, command: &str) -> bool {
        permitted(TV, writes, &["-s", TV, "shell", command])
    }

    #[test]
    fn a_read_only_tv_accepts_reads() {
        for command in [
            "getprop ro.serialno",
            "pm list packages -d --user 0",
            "dumpsys meminfo",
            "dumpsys package com.example.app",
            "dumpsys procstats --hours 3",
            "dumpsys usagestats | grep appLaunchCount=",
            "dumpsys dropbox --print data_app_crash 2>&1",
            "cat /proc/meminfo 2>/dev/null",
            "ip -o link show 2>/dev/null; echo ---; grep -H . /sys/class/net/*/address 2>/dev/null; true",
            "(device_config get alarm_manager min_interval) 2>/dev/null; printf '\\n%s\\n' $?",
            "(getprop a) 2>/dev/null; echo ---; (settings get global b) 2>/dev/null",
        ] {
            assert!(shell(false, command), "{command}");
        }
    }

    #[test]
    fn a_read_only_tv_refuses_writes_however_they_are_written() {
        for command in [
            "pm disable-user --user 0 com.example",
            "getprop a; pm uninstall com.example",
            "echo $(rm -rf /sdcard/x)",
            "echo `reboot`",
            "cat /proc/version > /sdcard/x",
            "getprop a\nreboot",
            "find /sdcard -name x -delete",
            "find /sdcard -execdir rm {} +",
            "find /sdcard -fprint0 /sdcard/x",
            "dumpsys batterystats --reset",
            "dumpsys batterystats --enable full-wake-history",
            "dumpsys procstats --clear",
            "dumpsys usagestats | dumpsys deviceidle force-idle",
            "ip -o addr add 192.0.2.7/24 dev wlan0",
            "dumpsys battery unplug",
            "settings put global a 1",
            "wm size 1280x720",
            "device_config put activity_manager max_cached_processes 4",
            "ip link set wlan0 down",
            "grep x /proc/version | sh",
            "input keyevent KEYCODE_MEDIA_PLAY",
            "am start -n com.example/.Main",
        ] {
            assert!(!shell(false, command), "{command}");
        }
    }

    #[tokio::test]
    async fn a_refusal_keeps_the_command_out_of_the_error() {
        let key = std::env::temp_dir().join("atvopt-no-such-key.pem");
        let guard = LiveGuard::new(DirectNetworkAdb::new(key), TV.into(), false);
        let error = guard.shell_bounded(TV, "rm secret").await.unwrap_err();
        assert!(!error.to_string().contains("secret"), "{error}");
        assert_eq!(guard.refused(), [format!("-s {TV} shell rm secret")]);
    }

    #[test]
    fn writes_need_enrollment_and_never_reach_another_transport() {
        assert!(shell(true, "pm disable-user --user 0 com.example"));
        for writes in [false, true] {
            assert!(!permitted(
                TV,
                writes,
                &["-s", "192.0.2.9:5555", "shell", "getprop a"]
            ));
            assert!(!permitted(TV, writes, &["connect", "192.0.2.9:5555"]));
            assert!(!permitted(TV, writes, &["pair", TV, "123456"]));
        }
        assert!(!permitted(TV, false, &["-s", TV, "reboot"]));
        assert!(!permitted(TV, false, &["-s", TV, "install", "x.apk"]));
    }
}
