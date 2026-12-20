use serde::{Deserialize, Serialize};

/// A wireless-debugging / network-debugging service found over mDNS on the LAN.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredAdbDevice {
    pub name: String,
    /// Optional Cast TXT display metadata for this endpoint, not verified identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friendly_name: Option<String>,
    /// IPv4 when the TV has one; otherwise bracketed IPv6 (`[2001:db8::5]`, or
    /// `[fe80::1%3]` with a numeric scope), so `"{host}:{port}"` is a socket address.
    pub host: String,
    pub port: u16,
    /// mDNS service type, e.g. `_adb-tls-pairing._tcp.`, `_adb-tls-connect._tcp.`
    /// or the legacy `_adb._tcp.`.
    pub service: String,
}

/// Payload of [`NETWORK_CHANGED_EVENT`](crate::NETWORK_CHANGED_EVENT): the phone's
/// default network changed in a way that can strand an open TV connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkChange {
    /// `lost` (no default network), `changed` (a different one) or `addresses`
    /// (an address this phone had on it is gone).
    pub reason: String,
}

impl NetworkChange {
    /// One message from the Kotlin network watcher; anything malformed is dropped.
    #[cfg_attr(not(mobile), allow(dead_code))]
    pub(crate) fn from_channel_json(json: &str) -> Option<Self> {
        serde_json::from_str::<Self>(json)
            .ok()
            .filter(|change| !change.reason.is_empty())
    }
}

/// Payload of [`PHONE_NETWORK_EVENT`](crate::PHONE_NETWORK_EVENT) and the app's
/// `phone_network` command: what the phone's networks say about reaching a TV on
/// the local network. `state` is one of [`PhoneNetwork::STATES`]; anything
/// unrecognized reads as `unknown`. `local_subnets` carries masked CIDRs for
/// active Wi-Fi/Ethernet interfaces when `state == "local"` and no VPN/tether
/// is active (empty otherwise).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneNetwork {
    pub state: String,
    #[serde(default, rename = "localSubnets")]
    pub local_subnets: Vec<String>,
}

impl PhoneNetwork {
    /// `cellular_only`: mobile data alone. `local`: Wi-Fi or Ethernet is up.
    /// `other`: a VPN or another non-mobile network. `offline`: no network.
    pub const STATES: [&'static str; 5] = ["cellular_only", "local", "other", "offline", "unknown"];

    pub fn unknown() -> Self {
        Self {
            state: "unknown".into(),
            local_subnets: Vec::new(),
        }
    }

    /// One message from the Kotlin watcher; anything it doesn't name reads as unknown.
    pub fn from_channel_json(json: &str) -> Self {
        serde_json::from_str::<Self>(json)
            .map(Self::normalized)
            .unwrap_or_else(|_| Self::unknown())
    }

    pub fn normalized(mut self) -> Self {
        if !Self::STATES.contains(&self.state.as_str()) {
            return Self::unknown();
        }
        if self.state != "local" {
            self.local_subnets.clear();
        } else {
            self.local_subnets = self
                .local_subnets
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        self
    }
}

/// What the Kotlin create-document picker reported: `saved` only after the whole file was
/// written to the document the user chose; `false` when they backed out of the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveCopyResponse {
    pub saved: bool,
    /// The provider's display name for the new document, when it reports one.
    #[serde(default)]
    pub name: Option<String>,
}

/// What the Kotlin open-document picker reported: `picked` is false when the user backed out.
/// Each file was copied, whole and under the caps sent, into the staging folder named in the
/// request; the rest of the validation is the app's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickDocumentsResponse {
    pub picked: bool,
    #[serde(default)]
    pub files: Vec<PickedDocument>,
}

/// One picked document's staged copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedDocument {
    /// The provider's display name; empty when it reports none. Untrusted: not a path.
    #[serde(default)]
    pub name: String,
    /// Bytes copied.
    pub size: u64,
    /// The staged copy, inside the requested folder.
    pub file: String,
}

// Payloads sent across the JNI bridge to the Kotlin AdbPlugin's @Commands.
// Bridge-only, so gated off host builds where the desktop stub never sends them.

#[cfg(mobile)]
#[derive(Debug, Serialize)]
pub(crate) struct DiscoverPayload {
    #[serde(rename = "timeoutMs")]
    pub timeout_ms: u64,
}

#[cfg(mobile)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestLabResponse {
    pub test_lab: bool,
}

#[cfg(mobile)]
#[derive(Debug, Deserialize)]
pub(crate) struct DiscoverResponse {
    pub devices: Vec<DiscoveredAdbDevice>,
}

/// An Android TV Remote Protocol v2 service advertised on the local network (`_androidtvremote2._tcp.`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredRemoteTv {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub service: String,
}

#[cfg(mobile)]
#[derive(Debug, Deserialize)]
pub(crate) struct DiscoverRemoteResponse {
    pub devices: Vec<DiscoveredRemoteTv>,
}

/// Runtime Android UI mode (`UI_MODE_TYPE_TELEVISION`) and local Fire OS
/// evidence reported by the Android host running this app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeFormFactor {
    #[serde(default)]
    pub is_television: bool,
    #[serde(default)]
    pub has_leanback: bool,
    /// `"fire_os"`, `"not_fire_os"`, or `"unknown"`.
    #[serde(default = "default_fire_os_unknown")]
    pub fire_os_evidence: String,
    #[serde(default)]
    pub android_sdk: Option<u32>,
}

fn default_fire_os_unknown() -> String {
    "unknown".into()
}

impl Default for RuntimeFormFactor {
    fn default() -> Self {
        Self {
            is_television: false,
            has_leanback: false,
            fire_os_evidence: default_fire_os_unknown(),
            android_sdk: None,
        }
    }
}

/// One-shot launch target captured from Android launcher shortcuts or intents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchTarget {
    pub mode: String,
    pub remote_id: Option<String>,
}

#[cfg(mobile)]
#[derive(Debug, Deserialize)]
pub(crate) struct LaunchTargetResponse {
    pub target: Option<LaunchTarget>,
}

#[cfg(mobile)]
#[derive(Serialize)]
pub(crate) struct WatchNetworkPayload {
    pub channel: tauri::ipc::Channel,
}

#[cfg(mobile)]
#[derive(Serialize)]
pub(crate) struct SaveCopyPayload<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub mime: &'a str,
}

#[cfg(mobile)]
#[derive(Serialize)]
pub(crate) struct ShareFilePayload<'a> {
    pub path: &'a str,
    pub mime: &'a str,
}

#[cfg(mobile)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PickDocumentsPayload<'a> {
    pub dir: &'a str,
    pub max_files: u32,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    #[test]
    fn friendly_name_is_optional_display_metadata_and_keeps_the_raw_adb_instance() {
        let mut device: DiscoveredAdbDevice = serde_json::from_str(
            r#"{"name":"adb-tv-a","host":"192.0.2.10","port":5555,"service":"_adb._tcp."}"#,
        )
        .unwrap();
        assert!(device.friendly_name.is_none());
        device.friendly_name = Some("Studio TV".to_string());
        let value = serde_json::to_value(&device).unwrap();
        assert_eq!(value["friendly_name"], "Studio TV");
        assert_eq!(value["name"], "adb-tv-a");
        assert_eq!(value["port"], 5555);
    }

    #[test]
    fn network_change_parses_the_kotlin_watcher_message() {
        for reason in ["lost", "changed", "addresses"] {
            let json = format!(r#"{{"reason":"{reason}"}}"#);
            assert_eq!(
                NetworkChange::from_channel_json(&json),
                Some(NetworkChange {
                    reason: reason.to_string()
                })
            );
        }
    }

    #[test]
    fn phone_network_reads_the_kotlin_watcher_and_defaults_to_unknown() {
        for state in PhoneNetwork::STATES {
            let json = format!(r#"{{"state":"{state}"}}"#);
            assert_eq!(PhoneNetwork::from_channel_json(&json).state, state);
            assert!(PhoneNetwork::from_channel_json(&json)
                .local_subnets
                .is_empty());
        }
        let local = PhoneNetwork::from_channel_json(
            r#"{"state":"local","localSubnets":["10.42.0.0/16"," 192.168.1.0/24 ",""]}"#,
        );
        assert_eq!(local.state, "local");
        assert_eq!(local.local_subnets, vec!["10.42.0.0/16", "192.168.1.0/24"]);
        let cleared = PhoneNetwork::from_channel_json(
            r#"{"state":"cellular_only","localSubnets":["10.42.0.0/16"]}"#,
        );
        assert_eq!(cleared.state, "cellular_only");
        assert!(cleared.local_subnets.is_empty());
        for json in ["", "null", "{}", r#"{"state":"wifi"}"#, r#"{"state":3}"#] {
            assert_eq!(
                PhoneNetwork::from_channel_json(json),
                PhoneNetwork::unknown(),
                "{json}"
            );
        }
    }

    #[test]
    fn save_copy_response_reads_the_kotlin_result() {
        let saved: SaveCopyResponse =
            serde_json::from_str(r#"{"saved":true,"name":"tv-screenshot.png"}"#).unwrap();
        assert_eq!(saved.name.as_deref(), Some("tv-screenshot.png"));
        let canceled: SaveCopyResponse = serde_json::from_str(r#"{"saved":false}"#).unwrap();
        assert!(!canceled.saved);
        assert_eq!(canceled.name, None);
    }

    #[test]
    fn pick_documents_response_reads_the_kotlin_result() {
        let picked: PickDocumentsResponse = serde_json::from_str(
            r#"{"picked":true,"files":[{"name":"movie.mkv","size":42,"file":"/cache/imports/x/0.part"},{"size":1,"file":"/cache/imports/x/1.part"}]}"#,
        )
        .unwrap();
        assert_eq!(picked.files.len(), 2);
        assert_eq!(picked.files[0].name, "movie.mkv");
        assert_eq!(picked.files[1].name, "");
        let canceled: PickDocumentsResponse = serde_json::from_str(r#"{"picked":false}"#).unwrap();
        assert!(!canceled.picked);
        assert!(canceled.files.is_empty());
    }

    #[test]
    fn malformed_network_change_is_dropped() {
        for json in ["", "null", "{}", r#"{"reason":""}"#, r#"{"reason":3}"#] {
            assert_eq!(NetworkChange::from_channel_json(json), None, "{json}");
        }
    }

    // The app connects with `format!("{host}:{port}").parse::<SocketAddr>()`, so the
    // host forms the Kotlin discovery emits (Java's uncompressed IPv6 text, numeric scope)
    // must parse, and a bare IPv6 host must not be what it emits.
    #[test]
    fn discovered_hosts_form_socket_addresses() {
        for host in [
            "192.168.1.20",
            "[2001:db8:0:0:0:0:0:5]",
            "[fe80:0:0:0:1c2d:3e4f:5a6b:7c8d%3]",
        ] {
            let address = format!("{host}:5555");
            assert!(address.parse::<SocketAddr>().is_ok(), "{address}");
        }
        assert!("fe80::1:5555".parse::<SocketAddr>().is_err());
        assert!("[fe80::1%wlan0]:5555".parse::<SocketAddr>().is_err());
    }
}
