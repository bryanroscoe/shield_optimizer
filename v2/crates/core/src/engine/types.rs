//! Core types shared across the engine and the host layer.

use serde::{Deserialize, Serialize};

/// Connection type for a device — network (ADB-over-TCP) or USB (cable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionType {
    Network,
    Usb,
}

/// State a device can be in per `adb devices` output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceStatus {
    /// Authorized and ready to accept commands.
    Device,
    /// Awaiting user acceptance of the "Allow USB debugging" prompt.
    Unauthorized,
    /// Listed by ADB but not reachable.
    Offline,
}

impl DeviceStatus {
    pub fn from_adb_str(s: &str) -> Option<Self> {
        match s {
            "device" => Some(Self::Device),
            "unauthorized" => Some(Self::Unauthorized),
            "offline" => Some(Self::Offline),
            _ => None,
        }
    }
}

/// Properties harvested from a device via `getprop` and `settings get`.
/// Used by `detect_device_type` and shown in the Profile view.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceProperties {
    /// User-set device name from `settings get global device_name`.
    pub friendly_name: Option<String>,
    /// `getprop ro.product.brand`.
    pub brand: String,
    /// `getprop ro.product.model`.
    pub model: String,
    /// `getprop ro.product.device` (codename — e.g. mdarcy, sif, foster).
    pub device_codename: String,
    /// `getprop ro.product.manufacturer`.
    pub manufacturer: String,
    /// `getprop ro.build.version.release` (e.g. "11", "12").
    pub android_release: String,
    /// `getprop ro.build.version.sdk` (numeric API level).
    pub sdk_level: String,
    /// `getprop ro.build.id`.
    pub build_id: String,
    /// `getprop ro.board.platform`.
    pub board_platform: String,
    /// `getprop ro.build.characteristics` — comma-separated list that includes
    /// `tv` on Android TV / Google TV devices. The signal that distinguishes a
    /// TV from a phone or tablet sharing the same brand (e.g. Google Pixel).
    #[serde(default)]
    pub characteristics: String,
    /// `getprop ro.serialno` — the stable hardware identity used to recognize
    /// the same TV when its IP or ADB port changes. Empty when unreadable.
    #[serde(default)]
    pub serial_number: String,
    /// `pm has-feature android.software.leanback` — the platform's own answer
    /// to "is this a TV?". A second, independent signal from
    /// `characteristics`: plenty of shipping boxes (the Xiaomi TV Box S 3rd
    /// gen among them) report something else entirely there while still being
    /// leanback devices. `None` when the device did not answer `true` or
    /// `false` — an unreadable answer is not a "no".
    #[serde(default)]
    pub leanback: Option<bool>,
    /// `getprop ro.product.name`. Empty when unreadable.
    #[serde(default)]
    pub product: String,
    /// `getprop ro.build.version.name` (e.g. `"Fire OS 8.1.8.5 (RS8185.3891N)"`
    /// on Fire TV; empty on standard Android TV builds).
    #[serde(default)]
    pub build_version_name: String,
}

/// A connected device — what the device list shows and what every action targets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    /// 1-based menu index (matches the v1 numbered-shortcut layer).
    pub id: u32,
    /// ADB serial — `IP:port` for network, OEM serial for USB.
    pub serial: String,
    /// User-visible name. Custom from `device_name` setting if set, else brand-based.
    pub name: String,
    /// Friendly model string (e.g. "Shield TV Pro (2019)").
    pub model: String,
    /// Detected device type.
    pub device_type: super::detection::DeviceType,
    /// What the device actually told us about being a TV. Distinct from
    /// `device_type`: `Unknown` there means "no catalog match", which is not
    /// the same claim as "this is not a TV". Computed by
    /// [`super::detection::tv_evidence`] from the harvested properties, and
    /// `Unknown` whenever `properties` is `None`.
    #[serde(default)]
    pub tv_evidence: super::detection::TvEvidence,
    /// Current ADB state.
    pub status: DeviceStatus,
    /// USB vs Network.
    pub connection: ConnectionType,
    /// Properties from getprop, if status is `Device`. None otherwise.
    pub properties: Option<DeviceProperties>,
    /// How well the app is known to work on this TV. Informational only;
    /// `unknown` whenever `properties` is `None`.
    #[serde(default)]
    pub support: super::support::SupportInfo,
}

/// What action the wizard should take against an app — disable vs uninstall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionMethod {
    /// `pm disable-user --user 0 <pkg>` — reversible.
    Disable,
    /// `pm uninstall --user 0 <pkg>` — semi-reversible (Play Store / install-existing).
    Uninstall,
}

/// Risk tier surfaced in the UI — controls coloring and confirmation defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskTier {
    Safe,
    Medium,
    High,
    Advanced,
}

/// High-level group used to organize optional apps in Optimize views.
///
/// Authored cleanly in the JSON catalogs rather than hardcoding package lists
/// in UI or Rust. Unknown or uncategorized entries default to `Other`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    Bloat,
    Streaming,
    Utilities,
    TvFeatures,
    #[default]
    Other,
}

/// One entry in the bloat list — direct port of v1's app schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    /// Android package id, e.g. `com.netflix.ninja`.
    pub package: String,
    /// User-visible display name.
    pub name: String,
    /// Disable vs uninstall.
    pub method: ActionMethod,
    /// Risk tier.
    pub risk: RiskTier,
    /// Functional group for organizing Optimize lists cleanly.
    #[serde(default)]
    pub category: AppCategory,
    /// One-line description shown when Optimize mode prompts.
    pub optimize_description: String,
    /// One-line description shown when Restore mode prompts.
    pub restore_description: String,
    /// Pre-select YES in the Optimize prompt's default.
    #[serde(default)]
    pub default_optimize: bool,
    /// Pre-select YES in the Restore prompt's default.
    #[serde(default)]
    pub default_restore: bool,
    /// Whether this package has a real Google Play listing at this exact id
    /// (audited per-package). Drives whether the UI shows a "Play Store" button
    /// — system components and defunct apps have no listing, so the button
    /// would 404. Defaults to false for safety if a list omits it.
    #[serde(default)]
    pub play_store: bool,
    /// The service/app is discontinued (Stadia, Quibi, …). Defunct apps are safe
    /// to uninstall even without a Play Store listing — there's nothing to get
    /// back. Feeds the uninstall-safety gate via `reinstallable`.
    #[serde(default)]
    pub defunct: bool,
    /// We'd suggest uninstalling this app rather than disabling it, but the
    /// default stays Disable, which can always be undone: the Optimize wizard
    /// labels Uninstall as recommended and leaves the choice to the person.
    /// Only offered where uninstall is (`reinstallable`, or a named sideload).
    #[serde(default)]
    pub uninstall_recommended: bool,
    /// Surface this app for the user to review and remove *if they don't use it*
    /// — any app people install or use by choice (streaming services, media
    /// players, game streaming, screensavers, file and ADB tools, VPNs, …) —
    /// distinct from auto-remove bloat (`default_optimize`) and apps you keep.
    /// The Optimize wizard shows these as candidates with a usage signal but
    /// defaults them to Skip, and nothing arms them in bulk.
    #[serde(default)]
    pub review: bool,
    /// When a person last reviewed this entry's classification, `YYYY-MM-DD`.
    /// Provenance for the reader only: no verdict or action reads it, so an
    /// old or missing date never changes what the app does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
    /// Short evidence notes or URLs behind the classification.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    /// Device families this entry applies to (`shield`, `googletv`). Records
    /// the list it lives in, which is what `for_device` selects on; the loader
    /// tests reject a scope that disagrees with that list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device_scope: Vec<String>,
}

impl AppEntry {
    /// Can the user get this app back easily after uninstalling? True when it
    /// has a Play Store listing, or it's defunct (nothing to get back). Drives
    /// whether uninstall is a safe recommendation vs disable.
    pub fn reinstallable(&self) -> bool {
        self.play_store || self.defunct
    }

    /// Store-aware reinstallability. Fire OS ships without the Google Play
    /// Store, so `play_store: true` does not make an app safely uninstallable
    /// there; only defunct apps remain uninstallable by default on Fire OS.
    pub fn reinstallable_for(&self, is_fire_os: bool) -> bool {
        if is_fire_os {
            self.defunct
        } else {
            self.reinstallable()
        }
    }

    /// The method actually safe to recommend. Uninstall is downgraded to disable
    /// for apps that aren't reinstallable — removing one you can't get back from
    /// the Play Store (and isn't defunct) is a trap, so prefer the reversible
    /// disable. The curated `method` stays as authored; this is the gate.
    pub fn safe_method(&self) -> ActionMethod {
        self.safe_method_for(false)
    }

    /// Same as [`Self::safe_method`], accounting for Fire OS lacking Google Play.
    pub fn safe_method_for(&self, is_fire_os: bool) -> ActionMethod {
        if self.method == ActionMethod::Uninstall && !self.reinstallable_for(is_fire_os) {
            ActionMethod::Disable
        } else {
            self.method
        }
    }

    /// An ordinary store app: listed on the Play Store, still a live service,
    /// not something the TV ships with and Reinstall restores, and not a
    /// high-risk or advanced system piece. Only these are ever offered
    /// Uninstall as a store app (#325). Mirrors `canOfferStoreUninstall` in
    /// `src/lib/recommendation.ts`.
    pub fn ordinary_store_app(&self) -> bool {
        self.play_store
            && !self.defunct
            && !self.default_restore
            && matches!(self.risk, RiskTier::Safe | RiskTier::Medium)
    }

    /// Review rows suggest reversible Disable until installer provenance is
    /// verified. `User` (-3) includes sideloaded store apps and does not prove
    /// that Play can restore the installed version or its data. Mirrors both
    /// frontend `suggestedMethod` functions. Default Optimize rows keep
    /// `safe_method`; this only decides what a review row suggests.
    pub fn suggested_method(&self, _source: InstallSource) -> ActionMethod {
        ActionMethod::Disable
    }
}

/// How a package got onto this TV, for user 0. `User` is in
/// `pm list packages -3`; `Preinstalled` was listed but not there. `Unknown`
/// means the third-party read failed or the package isn't installed, and
/// claims nothing. `User` does not identify the installer: it includes both
/// Play-installed and sideloaded apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
    User,
    Preinstalled,
    #[default]
    Unknown,
}

/// Mode for an Optimize / Restore run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptimizeMode {
    Optimize,
    Restore,
}

/// What the engine computed for one app in an Optimize / Restore plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OptimizeAction {
    /// Run `pm disable-user --user 0 <pkg>`.
    Disable,
    /// Run `pm uninstall --user 0 <pkg>`.
    Uninstall,
    /// Run `pm enable <pkg>`.
    Enable,
    /// No-op — already in the right state.
    Skip { reason: SkipReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Package not present on the device at all.
    NotInstalled,
    /// Already disabled — Optimize is a no-op.
    AlreadyDisabled,
    /// Already enabled — Restore is a no-op.
    AlreadyEnabled,
    /// User explicitly chose skip in the wizard.
    UserChoice,
}

/// One row in a computed Optimize/Restore plan — what the engine intends to do,
/// before any ADB call is made.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizePlanItem {
    pub entry: AppEntry,
    pub action: OptimizeAction,
    /// MB of RAM currently in use by this package's processes, if running.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<f64>,
    /// Whether this TV's user installed it. Drives which removal a review
    /// row suggests (`AppEntry::suggested_method`).
    #[serde(default)]
    pub install_source: InstallSource,
}
