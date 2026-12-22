//! Session recording for an engine that doesn't record its own calls.
//!
//! `SubprocessAdb` writes session lines where it spawns `adb`. The built-in
//! engine never spawns anything, so it is wrapped in [`RecordedAdb`], which
//! writes the same lines for the same calls. Every other method is forwarded
//! unchanged: one left to its trait default would silently replace the real
//! driver's behavior.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use atv_optimizer_core::adb::driver::{
    AdbDeviceBinding, AdbOwnedService, BoundedShellOutput, NativeDiscoveryReport,
};
use atv_optimizer_core::adb::upload::UploadResult;
use atv_optimizer_core::adb::{
    AdbByteStream, AdbDriver, AdbOutput, AdbResult, ApprovalRequestOutcome, Leases,
    ScanConnectOutcome, ScanConnectionProgress, ServerStop, TrackedChild,
};

use super::driver::{record_bounded, record_bytes, record_text};

pub struct RecordedAdb {
    inner: Arc<dyn AdbDriver>,
}

impl RecordedAdb {
    pub fn new(inner: Arc<dyn AdbDriver>) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl AdbDriver for RecordedAdb {
    fn operation_leases(&self) -> Option<Arc<Leases>> {
        self.inner.operation_leases()
    }

    fn uses_host_server(&self) -> bool {
        self.inner.uses_host_server()
    }

    async fn discover_network(&self) -> AdbResult<NativeDiscoveryReport> {
        self.inner.discover_network().await
    }

    async fn scan_connect(
        &self,
        address: &str,
        valid_for: Duration,
    ) -> AdbResult<ScanConnectOutcome> {
        self.inner.scan_connect(address, valid_for).await
    }

    async fn scan_connection_progress(&self) -> ScanConnectionProgress {
        self.inner.scan_connection_progress().await
    }

    async fn forget_failed_scan_connect(&self, address: &str) {
        self.inner.forget_failed_scan_connect(address).await
    }

    async fn request_approval(&self, address: &str) -> AdbResult<ApprovalRequestOutcome> {
        self.inner.request_approval(address).await
    }

    async fn cancel_approval(&self, address: &str) -> AdbResult<()> {
        self.inner.cancel_approval(address).await
    }

    async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        let started = Instant::now();
        let result = self.inner.raw(args).await;
        record_text(args, started, &result);
        result
    }

    async fn raw_transfer(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        let started = Instant::now();
        let result = self.inner.raw_transfer(args).await;
        record_text(args, started, &result);
        result
    }

    async fn upload_file(
        &self,
        serial: &str,
        expected_hardware_id: &str,
        local: &Path,
        target: &str,
        expected_size: u64,
        overwrite: bool,
    ) -> AdbResult<UploadResult> {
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
        self.inner
            .pull_limited(serial, remote, local, max_bytes)
            .await
    }

    async fn shell(&self, serial: &str, command: &str) -> AdbResult<AdbOutput> {
        let started = Instant::now();
        let result = self.inner.shell(serial, command).await;
        record_text(&["-s", serial, "shell", command], started, &result);
        result
    }

    async fn shell_bounded(&self, serial: &str, command: &str) -> AdbResult<BoundedShellOutput> {
        let started = Instant::now();
        let result = self.inner.shell_bounded(serial, command).await;
        record_bounded(serial, started, &result);
        result
    }

    async fn raw_bytes(&self, args: &[&str]) -> AdbResult<Vec<u8>> {
        let started = Instant::now();
        let result = self.inner.raw_bytes(args).await;
        record_bytes(args, started, &result);
        result
    }

    async fn device_binding(&self, serial: &str) -> AdbResult<AdbDeviceBinding> {
        self.inner.device_binding(serial).await
    }

    async fn open_bound_device_service(
        &self,
        binding: &AdbDeviceBinding,
        service: &str,
        lifetime: Duration,
    ) -> AdbResult<AdbOwnedService> {
        self.inner
            .open_bound_device_service(binding, service, lifetime)
            .await
    }

    async fn open_device_service(
        &self,
        serial: &str,
        service: &str,
    ) -> AdbResult<Box<dyn AdbByteStream>> {
        self.inner.open_device_service(serial, service).await
    }

    async fn spawn(&self, args: &[&str]) -> AdbResult<TrackedChild> {
        self.inner.spawn(args).await
    }

    async fn stop_server(&self, timeout: Duration) -> ServerStop {
        self.inner.stop_server(timeout).await
    }
}
