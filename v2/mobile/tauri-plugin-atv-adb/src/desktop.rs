use tauri::{plugin::PluginApi, AppHandle, Runtime};

use crate::error::{Error, Result};
use crate::models::*;

pub fn init<R: Runtime, C: serde::de::DeserializeOwned>(
    _app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> Result<Adb<R>> {
    Ok(Adb(std::marker::PhantomData))
}

/// Host-build stub. mDNS discovery has no transport off Android, so it returns
/// an empty list — the app's WirelessAdb driver never reaches this on desktop,
/// but it keeps the crate compiling for `cargo test` / `cargo build` on CI hosts.
pub struct Adb<R: Runtime>(std::marker::PhantomData<fn() -> R>);

impl<R: Runtime> Adb<R> {
    pub fn remote_volume_keys(&self, _enabled: bool, _owner: String) -> Result<()> {
        Ok(())
    }

    /// Test Lab devices are Android phones; a host build is never one.
    pub fn is_test_lab(&self) -> bool {
        false
    }

    /// Host builds are not Android TVs.
    pub fn runtime_form_factor(&self) -> RuntimeFormFactor {
        RuntimeFormFactor::default()
    }

    /// A host build has no phone network to describe.
    pub fn phone_network(&self) -> Result<PhoneNetwork> {
        Ok(PhoneNetwork::unknown())
    }

    pub fn discover(&self, _timeout_ms: u64) -> Result<Vec<DiscoveredAdbDevice>> {
        Ok(Vec::new())
    }

    pub fn discover_remote(&self, _timeout_ms: u64) -> Result<Vec<DiscoveredRemoteTv>> {
        Ok(Vec::new())
    }

    pub fn take_launch_target(&self) -> Result<Option<LaunchTarget>> {
        Ok(None)
    }

    /// Saving to a document needs Android's picker; host builds have none.
    pub fn save_copy(&self, _path: &str, _name: &str, _mime: &str) -> Result<SaveCopyResponse> {
        Err(Error::ExportUnsupported)
    }

    pub fn share_file(&self, _path: &str, _mime: &str) -> Result<()> {
        Err(Error::ExportUnsupported)
    }

    /// Picking a document needs Android's picker; host builds have none.
    pub fn pick_documents(
        &self,
        _dir: &str,
        _max_files: u32,
        _max_file_bytes: u64,
        _max_total_bytes: u64,
    ) -> Result<PickDocumentsResponse> {
        Err(Error::ImportUnsupported)
    }
}
