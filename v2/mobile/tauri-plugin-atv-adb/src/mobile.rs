use tauri::{
    ipc::{Channel, InvokeResponseBody},
    plugin::{PluginApi, PluginHandle},
    AppHandle, Emitter, Runtime,
};

use crate::error::Result;
use crate::models::*;
use crate::{NETWORK_CHANGED_EVENT, PHONE_NETWORK_EVENT};

/// Must match the Kotlin plugin's package (the Android library namespace).
const PLUGIN_IDENTIFIER: &str = "app.tauri.atvadb";

pub fn init<R: Runtime, C: serde::de::DeserializeOwned>(
    app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> Result<Adb<R>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "AdbPlugin")?;
    // Without the watch the app still works; it notices a dropped TV on its heartbeat.
    if let Err(error) = watch_network(app, &handle) {
        eprintln!("atv-adb: network watch unavailable: {error}");
    }
    // Without it the app never warns about mobile data; nothing else depends on it.
    if let Err(error) = watch_phone_network(app, &handle) {
        eprintln!("atv-adb: phone network watch unavailable: {error}");
    }
    let emitter = app.clone();
    let channel: Channel = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            if let Ok(payload) = serde_json::from_str::<serde_json::Value>(&json) {
                let _ = emitter.emit("remote-volume-key", payload);
            }
        }
        Ok(())
    });
    if let Err(error) =
        handle.run_mobile_plugin::<()>("watchVolumeKeys", WatchNetworkPayload { channel })
    {
        eprintln!("atv-adb: volume keys unavailable: {error}");
    }
    Ok(Adb(handle))
}

/// Starts the Kotlin default-network watcher and re-emits each change it reports to
/// the frontend as [`NETWORK_CHANGED_EVENT`].
fn watch_network<R: Runtime>(app: &AppHandle<R>, handle: &PluginHandle<R>) -> Result<()> {
    let app = app.clone();
    let channel: Channel = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            if let Some(change) = NetworkChange::from_channel_json(&json) {
                let _ = app.emit(NETWORK_CHANGED_EVENT, change);
            }
        }
        Ok(())
    });
    handle.run_mobile_plugin::<()>("watchNetwork", WatchNetworkPayload { channel })?;
    Ok(())
}

/// Starts the Kotlin all-networks watcher and re-emits each new state as
/// [`PHONE_NETWORK_EVENT`].
fn watch_phone_network<R: Runtime>(app: &AppHandle<R>, handle: &PluginHandle<R>) -> Result<()> {
    let app = app.clone();
    let channel: Channel = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            let _ = app.emit(PHONE_NETWORK_EVENT, PhoneNetwork::from_channel_json(&json));
        }
        Ok(())
    });
    handle.run_mobile_plugin::<()>("watchPhoneNetwork", WatchNetworkPayload { channel })?;
    Ok(())
}

/// Rust-side handle to the Kotlin plugin. Its job is **mDNS discovery**
/// (Android's `NsdManager`) plus the network watch started in [`init`];
/// connect/shell/screencap/reboot are driven directly from Rust by the app's
/// `WirelessAdb` via the pure-Rust `adb_client` crate. Discovery blocks on the
/// JNI hop, so callers on an async runtime should wrap it in `spawn_blocking`.
pub struct Adb<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Adb<R> {
    pub fn remote_volume_keys(&self, enabled: bool, owner: String) -> Result<()> {
        #[derive(serde::Serialize)]
        struct Payload {
            enabled: bool,
            owner: String,
        }
        self.0
            .run_mobile_plugin::<()>("remoteVolumeKeys", Payload { enabled, owner })?;
        Ok(())
    }

    /// Whether this phone is a Google Play pre-launch / Firebase Test Lab device
    /// (`Settings.System` `firebase.test.lab` is `true`). Unreadable reads as no.
    pub fn is_test_lab(&self) -> bool {
        self.0
            .run_mobile_plugin::<TestLabResponse>("isTestLab", serde_json::json!({}))
            .map(|r| r.test_lab)
            .unwrap_or(false)
    }

    /// Runtime `UI_MODE_TYPE_TELEVISION` and local Fire OS evidence for 10-foot
    /// TV mode and local self-ADB policy checks. Unreadable reads as unknown.
    pub fn runtime_form_factor(&self) -> RuntimeFormFactor {
        self.0
            .run_mobile_plugin::<RuntimeFormFactor>("runtimeFormFactor", serde_json::json!({}))
            .unwrap_or_default()
    }

    /// What the phone's networks say right now. Blocks on the JNI hop.
    pub fn phone_network(&self) -> Result<PhoneNetwork> {
        let network: PhoneNetwork = self
            .0
            .run_mobile_plugin("phoneNetwork", serde_json::json!({}))?;
        Ok(network.normalized())
    }

    pub fn discover(&self, timeout_ms: u64) -> Result<Vec<DiscoveredAdbDevice>> {
        let res: DiscoverResponse = self
            .0
            .run_mobile_plugin("discover", DiscoverPayload { timeout_ms })?;
        Ok(res.devices)
    }

    pub fn discover_remote(&self, timeout_ms: u64) -> Result<Vec<DiscoveredRemoteTv>> {
        let res: DiscoverRemoteResponse = self
            .0
            .run_mobile_plugin("discoverRemote", DiscoverPayload { timeout_ms })?;
        Ok(res.devices)
    }

    pub fn take_launch_target(&self) -> Result<Option<LaunchTarget>> {
        let res: LaunchTargetResponse = self
            .0
            .run_mobile_plugin("takeLaunchTarget", serde_json::json!({}))?;
        Ok(res.target)
    }

    /// Opens Android's create-document picker and streams `path` into the chosen document.
    /// Blocks until the picker closes and the copy finishes.
    pub fn save_copy(&self, path: &str, name: &str, mime: &str) -> Result<SaveCopyResponse> {
        Ok(self
            .0
            .run_mobile_plugin("saveCopy", SaveCopyPayload { path, name, mime })?)
    }

    /// Opens the share sheet for `path`, which must sit in the FileProvider's
    /// `cache/exports/` folder. Returns once the sheet is shown, not when a receiver is done.
    pub fn share_file(&self, path: &str, mime: &str) -> Result<()> {
        self.0
            .run_mobile_plugin::<()>("shareFile", ShareFilePayload { path, mime })?;
        Ok(())
    }

    /// Opens Android's open-document picker and copies each picked document into `dir`
    /// (`<index>.part`), within the caps. Blocks until the picker closes and the copies finish.
    pub fn pick_documents(
        &self,
        dir: &str,
        max_files: u32,
        max_file_bytes: u64,
        max_total_bytes: u64,
    ) -> Result<PickDocumentsResponse> {
        Ok(self.0.run_mobile_plugin(
            "pickDocuments",
            PickDocumentsPayload {
                dir,
                max_files,
                max_file_bytes,
                max_total_bytes,
            },
        )?)
    }
}
