//! Parsers for ADB output. These are pure functions (no I/O); the driver
//! fetches strings and the parsers turn them into typed values.
//!
//! Tests pin behavior against fixtures captured from real Shield devices
//! (see `tests/fixtures/`).

use std::collections::HashMap;

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::engine::types::{ConnectionType, DeviceStatus};

/// A row from `adb devices`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceListEntry {
    pub serial: String,
    pub status: DeviceStatus,
    pub connection: ConnectionType,
}

/// A service advertised over mDNS and reported by `adb mdns services`.
///
/// Android 11+ wireless debugging listens on a *random* port that changes
/// every time it is toggled, and advertises that port over mDNS. Pairing and
/// connecting are separate services on separate ports — which is why guessing
/// `:5555` cannot reach a modern device (GitHub #88).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdnsService {
    /// Service instance name, e.g. `adb-58040DLCH005YV-jBeCEe`.
    pub instance: String,
    /// Service type, e.g. `_adb-tls-connect._tcp`.
    pub service: String,
    pub host: String,
    pub port: u16,
}

/// `_adb._tcp` — legacy network debugging, no pairing code (the Shield path).
pub const MDNS_SERVICE_LEGACY: &str = "_adb._tcp";
/// `_adb-tls-connect._tcp` — the Android 11+ endpoint to `adb connect` to.
pub const MDNS_SERVICE_CONNECT: &str = "_adb-tls-connect._tcp";
/// `_adb-tls-pairing._tcp` — the Android 11+ endpoint to `adb pair` against.
pub const MDNS_SERVICE_PAIRING: &str = "_adb-tls-pairing._tcp";

impl MdnsService {
    /// `host:port`, ready to hand to `adb connect` / `adb pair`.
    ///
    /// `adb mdns services` prints an IPv6 host bare; this brackets it, which
    /// is the form adb accepts and the form it uses for the transport key, so
    /// this can be compared directly against `adb devices` serials.
    pub fn endpoint(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// The hardware serial a Wireless debugging instance name embeds:
    /// `adb-<ro.serialno>-<random suffix>`. The pairing and connect services
    /// of one device carry different suffixes, so this, not the full name, is
    /// what ties them together. `None` for anything that does not have that
    /// shape, or whose serial is empty or `unknown`.
    pub fn instance_serial(&self) -> Option<&str> {
        instance_serial(&self.instance)
    }

    /// Can this be connected to directly? True for legacy `_adb._tcp` and for
    /// an already-paired `_adb-tls-connect._tcp`.
    pub fn is_connectable(&self) -> bool {
        self.service == MDNS_SERVICE_LEGACY || self.service == MDNS_SERVICE_CONNECT
    }

    /// Is this the pairing endpoint, which needs a code from the TV first?
    pub fn is_pairing(&self) -> bool {
        self.service == MDNS_SERVICE_PAIRING
    }
}

/// Is this adb transport key a network `host:port`? Dotted IPv4
/// (`192.168.1.5:5555`) or bracketed IPv6 (`[fe80::1]:41541`, the form adb
/// and [`MdnsService::endpoint`] use). A USB hardware serial is neither.
pub fn is_network_endpoint(serial: &str) -> bool {
    static IPV4_PORT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d+\.\d+\.\d+\.\d+:\d+$").unwrap());
    if IPV4_PORT.is_match(serial) {
        return true;
    }
    let Some(rest) = serial.strip_prefix('[') else {
        return false;
    };
    let Some((host, port)) = rest.split_once("]:") else {
        return false;
    };
    split_ipv6_zone(host).is_some() && port.parse::<u16>().is_ok_and(|p| p > 0)
}

/// An IPv6 literal and its zone, if any (`fe80::1%17`, `fe80::1%en0`). A zone
/// is an interface name or number: letters, digits, `_`, `.` and `-`, never
/// a colon, so `fe80::1%17:5555` is not an address.
pub fn split_ipv6_zone(text: &str) -> Option<(std::net::Ipv6Addr, Option<&str>)> {
    let (address, zone) = match text.split_once('%') {
        Some((address, zone)) => (address, Some(zone)),
        None => (text, None),
    };
    let valid_zone = zone.map_or(true, |zone| {
        !zone.is_empty()
            && zone
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    });
    if !valid_zone {
        return None;
    }
    Some((address.parse().ok()?, zone))
}

/// See [`MdnsService::instance_serial`].
pub fn instance_serial(instance: &str) -> Option<&str> {
    let rest = instance.strip_prefix("adb-")?;
    let (serial, suffix) = rest.rsplit_once('-')?;
    let serial = serial.trim();
    if serial.is_empty() || suffix.is_empty() || serial.eq_ignore_ascii_case("unknown") {
        return None;
    }
    Some(serial)
}

/// A DNS-SD instance name is one DNS label, at most 63 bytes.
const MAX_INSTANCE_NAME_LEN: usize = 63;

/// Can this name a device's mDNS service instance in adb's text output?
/// Printable ASCII without spaces or brackets, and no longer than a DNS
/// label, so it survives `[guid=...]` and the whitespace-separated
/// `adb mdns services` columns unchanged. Anything else is not repeated.
pub fn is_reportable_instance_name(name: &str) -> bool {
    (1..=MAX_INSTANCE_NAME_LEN).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'[' && b != b']')
}

/// The name a device gave itself while pairing, from `adb pair` output:
/// `Successfully paired to 192.168.1.5:37199 [guid=adb-SERIAL-a1B2c3]`.
/// The device sends it inside the PIN-authenticated exchange, so it names
/// the device that showed the PIN. `None` when absent or unusable.
pub fn pair_output_guid(output: &str) -> Option<&str> {
    let start = output.find("[guid=")? + "[guid=".len();
    let rest = &output[start..];
    let guid = &rest[..rest.find(']')?];
    is_reportable_instance_name(guid).then_some(guid)
}

/// Parse `adb mdns services` output.
///
/// Sample input (tab-separated in real output):
/// ```text
/// List of discovered mdns services
/// adb-58040DLCH005YV-jBeCEe   _adb-tls-connect._tcp   192.168.42.211:41541
/// adb-0323716101827           _adb._tcp               192.168.42.71:5555
/// ```
///
/// Rows that are malformed, carry no port, or name a service we do not
/// understand are dropped rather than guessed at — a wrong endpoint here is
/// indistinguishable to the user from a device that is not there.
pub fn parse_mdns_services(output: &str) -> Vec<MdnsService> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of discovered") {
            continue;
        }
        let mut cols = line.split_whitespace();
        let (Some(instance), Some(service), Some(endpoint)) =
            (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        if !service.starts_with("_adb") {
            continue;
        }
        // rsplit: an IPv6 literal contains colons of its own.
        let Some((host, port)) = endpoint.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port.parse::<u16>() else {
            continue;
        };
        if host.is_empty() || port == 0 {
            continue;
        }
        out.push(MdnsService {
            instance: instance.to_string(),
            service: service.to_string(),
            host: host.to_string(),
            port,
        });
    }
    out
}

/// `adb mdns services` text for services a driver observed itself, in the
/// format [`parse_mdns_services`] reads back. A row whose instance the
/// columns cannot carry is left out rather than mangled.
pub fn render_mdns_services(services: &[MdnsService]) -> String {
    let mut out = String::from("List of discovered mdns services\n");
    for s in services {
        if !is_reportable_instance_name(&s.instance)
            || !s.service.starts_with("_adb")
            || s.service.chars().any(char::is_whitespace)
            || s.host.is_empty()
            || s.host.chars().any(char::is_whitespace)
            || s.port == 0
        {
            continue;
        }
        out.push_str(&format!(
            "{}\t{}\t{}\n",
            s.instance,
            s.service,
            s.endpoint()
        ));
    }
    out
}

/// How strongly an endpoint is preferred when one advertisement carries
/// several addresses: IPv4 first (what platform-tools connects to), then
/// routable IPv6, then link-local IPv6, which only works with a zone.
pub fn endpoint_preference(endpoint: &str) -> u8 {
    match endpoint.parse::<std::net::SocketAddr>() {
        Ok(std::net::SocketAddr::V4(_)) => 0,
        Ok(std::net::SocketAddr::V6(v6)) if !is_ipv6_link_local(v6.ip()) => 1,
        Ok(std::net::SocketAddr::V6(_)) => 2,
        Err(_) => 3,
    }
}

/// fe80::/10, the only IPv6 range whose address needs a zone (`%17`).
pub fn is_ipv6_link_local(ip: &std::net::Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

/// The usable services in a native discovery snapshot `elapsed` after it was
/// received: observed in that browse window, younger than the observation
/// limit, and with an endpoint the snapshot validated. The host keeps the
/// numeric IPv6 scope from that endpoint. Each endpoint is listed once, and
/// the addresses of one advertisement come in [`endpoint_preference`] order.
pub fn native_mdns_services(
    report: &super::NativeDiscoveryReport,
    elapsed: std::time::Duration,
) -> Vec<MdnsService> {
    use super::NativeServiceKind;
    let mut services = report
        .advertisements
        .iter()
        .filter(|row| {
            !row.cached
                && u128::from(row.observed_age_ms) + elapsed.as_millis()
                    < u128::from(report.observation_max_age_ms)
        })
        .filter_map(|row| {
            let endpoint = row.connect_address.as_deref()?;
            let socket = endpoint.parse::<std::net::SocketAddr>().ok()?;
            if socket.port() == 0 || socket.port() != row.port {
                return None;
            }
            let service = match row.service_kind {
                NativeServiceKind::LegacyAdb => MDNS_SERVICE_LEGACY,
                NativeServiceKind::TlsConnect => MDNS_SERVICE_CONNECT,
                NativeServiceKind::TlsPairing => MDNS_SERVICE_PAIRING,
            };
            let suffix = format!(".{service}.local.");
            let instance = if row.instance.to_ascii_lowercase().ends_with(&suffix) {
                row.instance[..row.instance.len() - suffix.len()].to_string()
            } else {
                row.instance.clone()
            };
            let host = endpoint.rsplit_once(':')?.0.to_string();
            Some(MdnsService {
                instance,
                service: service.to_string(),
                host,
                port: row.port,
            })
        })
        .collect::<Vec<_>>();
    // The same routable address heard on two interfaces is one endpoint.
    let mut seen = std::collections::HashSet::new();
    services.retain(|s| {
        seen.insert((
            s.instance.to_ascii_lowercase(),
            s.service.clone(),
            s.endpoint(),
        ))
    });
    services.sort_by_key(|s| endpoint_preference(&s.endpoint()));
    services
}

/// Parse `adb devices` output into a structured list.
///
/// Sample input (tab-separated columns in real output):
/// ```text
/// List of devices attached
/// 192.168.42.71:5555    device
/// 192.168.42.143:5555   unauthorized
/// emulator-5554         device
/// ```
pub fn parse_device_list(adb_devices_output: &str) -> Vec<DeviceListEntry> {
    let mut entries = Vec::new();
    for line in adb_devices_output.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") {
            continue;
        }
        // Each line: <serial>\t<status>
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(status_str) = parts.next() else {
            continue;
        };
        let Some(status) = DeviceStatus::from_adb_str(status_str) else {
            continue;
        };
        // Network if it's an `ip:port` serial OR an mDNS wireless-debugging
        // serial (Android 11+ pairs over `_adb-tls-connect._tcp` etc.; those
        // never look like `ip:port` but always carry the `_tcp` service tag).
        // USB serials are plain hardware ids and contain neither.
        let connection = if is_network_endpoint(serial) || serial.contains("._tcp") {
            ConnectionType::Network
        } else {
            ConnectionType::Usb
        };
        entries.push(DeviceListEntry {
            serial: serial.to_string(),
            status,
            connection,
        });
    }
    entries
}

/// One entry from `ls -lA` on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size_bytes: u64,
    /// `YYYY-MM-DD HH:MM`, as toybox prints it.
    pub modified: String,
}

/// Parse toybox `ls -lA` output into entries. Skips the `total N` header and
/// any line that doesn't match the 8-column shape (column counts are stable
/// across Android's toybox builds; names may contain spaces, so the name is
/// the regex tail rather than a whitespace split). Symlinks keep the link
/// name and drop the `-> target` part.
pub fn parse_ls_output(output: &str) -> Vec<FileEntry> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([a-zA-Z?-])[rwxsStT?-]{9}\s+\d+\s+\S+\s+\S+\s+(\d+)\s+(\d{4}-\d{2}-\d{2})\s+(\d{2}:\d{2})\s+(.+)$",
        )
        .unwrap()
    });
    let mut entries = Vec::new();
    for line in output.lines() {
        let Some(c) = ROW.captures(line.trim_end()) else {
            continue;
        };
        let kind = &c[1];
        let is_symlink = kind == "l";
        let raw_name = &c[5];
        let name = if is_symlink {
            raw_name.split(" -> ").next().unwrap_or(raw_name)
        } else {
            raw_name
        };
        entries.push(FileEntry {
            name: name.to_string(),
            is_dir: kind == "d",
            is_symlink,
            size_bytes: c[2].parse().unwrap_or(0),
            modified: format!("{} {}", &c[3], &c[4]),
        });
    }
    entries
}

/// Parse the `package:<name>` lines that `pm list packages [-d|-e|-u]` emits.
pub fn parse_installed_packages_output(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Same shape but kept as a distinct name for call-site clarity.
pub fn parse_disabled_packages_output(output: &str) -> Vec<String> {
    parse_installed_packages_output(output)
}

/// One row of the `Total PSS by process:` section of `dumpsys meminfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessMemory {
    /// The process name exactly as the device reported it: `com.foo:remote`,
    /// `android.hardware.audio@6.0-service-msd`, `/system/bin/surfaceflinger`.
    pub process: String,
    /// `None` when the row carried no `(pid N …)` suffix.
    pub pid: Option<u32>,
    pub kb: u64,
}

/// The package id a process name could belong to, if it has the shape of one.
///
/// Android names an app's processes `<package>` or `<package>:<suffix>`, so a
/// `:suffix` is stripped to find the owner. Anything else — a path, a HAL
/// (`foo@2.1-service`), a bare word like `system` or `zygote` — has no package
/// and gets `None`; it is never trimmed until something package-shaped is left.
///
/// This is only a candidate. A process can be named anything, so the caller
/// must still confirm the candidate against the installed package list before
/// treating the row as that app.
pub fn package_for_process(process: &str) -> Option<&str> {
    static PACKAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+$").unwrap()
    });
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.]+$").unwrap());

    let owner = match process.split_once(':') {
        Some((owner, suffix)) if SUFFIX.is_match(suffix) => owner,
        Some(_) => return None,
        None => process,
    };
    PACKAGE.is_match(owner).then_some(owner)
}

/// Parse every row of the `Total PSS by process:` section of `dumpsys meminfo`,
/// one entry per process, keeping the full name and PID.
///
/// Per v1's Get-AppMemoryMap learnings: per-process query (`dumpsys meminfo <pkg>`)
/// is unreliable across Android versions; the system-wide section is robust.
pub fn parse_pss_by_process(meminfo: &str) -> Vec<ProcessMemory> {
    // `   85,413K: com.google.android.katniss:interactor (pid 15826 state 5 oom 150)`
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*([\d,]+)K:\s+(\S.*?)(?:\s+\(pid\s+(\d+)[^)]*\))?\s*$").unwrap()
    });

    let mut rows = Vec::new();
    let mut in_section = false;
    for line in meminfo.lines() {
        if line.contains("Total PSS by process:") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if line.trim().is_empty() {
            break;
        }
        let Some(caps) = ROW.captures(line) else {
            continue;
        };
        let Ok(kb) = caps[1].replace(',', "").parse::<u64>() else {
            continue;
        };
        rows.push(ProcessMemory {
            process: caps[2].to_string(),
            pid: caps.get(3).and_then(|m| m.as_str().parse().ok()),
            kb,
        });
    }
    rows
}

/// Package → MB, from the `Total PSS by process:` section. A package's
/// `:subprocess` rows are summed into it; rows with no package-shaped name
/// (native daemons, HALs, `system`) are left out rather than trimmed into one.
pub fn parse_dumpsys_meminfo(meminfo: &str) -> HashMap<String, f64> {
    let mut totals_kb: HashMap<String, u64> = HashMap::new();
    for row in parse_pss_by_process(meminfo) {
        if let Some(pkg) = package_for_process(&row.process) {
            *totals_kb.entry(pkg.to_string()).or_insert(0) += row.kb;
        }
    }
    totals_kb
        .into_iter()
        .map(|(pkg, kb)| (pkg, kb_to_mb(kb)))
        .collect()
}

/// Kilobytes to megabytes, rounded to one decimal place.
pub fn kb_to_mb(kb: u64) -> f64 {
    (kb as f64 / 1024.0 * 10.0).round() / 10.0
}

/// Stable alias for callers that want to be explicit about what they're getting.
pub fn parse_total_pss_by_process(meminfo: &str) -> HashMap<String, f64> {
    parse_dumpsys_meminfo(meminfo)
}

/// When an app was last opened, from `dumpsys usagestats`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppUsage {
    /// `"YYYY-MM-DD HH:MM:SS"` of the last foreground use, or `None` if the app
    /// has never been opened (usagestats reports the 1969/1970 epoch for that).
    pub last_used: Option<String>,
    /// How many times the app has been launched (0 ⇒ never).
    pub launch_count: u32,
}

/// Parse per-package last-used + launch count from `dumpsys usagestats`. Each
/// package's usage appears across several stat buckets; we keep the most recent
/// `lastTimeUsed` and the highest `appLaunchCount` seen. A `1969`/`1970`
/// timestamp means "never opened" and maps to `last_used: None`.
pub fn parse_usage_stats(dumpsys: &str) -> HashMap<String, AppUsage> {
    // One package's stats sit on a single line:
    //   package=<id> totalTimeUsed="…" lastTimeUsed="YYYY-MM-DD HH:MM:SS" … appLaunchCount=N …
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"package=(\S+).*?lastTimeUsed="([^"]*)".*?appLaunchCount=(\d+)"#).unwrap()
    });

    let mut out: HashMap<String, AppUsage> = HashMap::new();
    for caps in ROW.captures_iter(dumpsys) {
        let package = caps[1].to_string();
        let raw_last = &caps[2];
        let count: u32 = caps[3].parse().unwrap_or(0);
        // Epoch 0 in any local timezone renders as 1969-12-31 or 1970-01-01.
        let last_used = if raw_last.starts_with("1969") || raw_last.starts_with("1970") {
            None
        } else {
            Some(raw_last.to_string())
        };

        let entry = out.entry(package).or_insert(AppUsage {
            last_used: None,
            launch_count: 0,
        });
        entry.launch_count = entry.launch_count.max(count);
        // "YYYY-MM-DD HH:MM:SS" sorts lexically == chronologically, so keep the
        // larger string. Any real date beats `None` (never used).
        match (&entry.last_used, &last_used) {
            (Some(existing), Some(candidate)) if candidate > existing => {
                entry.last_used = last_used;
            }
            (None, Some(_)) => entry.last_used = last_used,
            _ => {}
        }
    }
    out
}

/// Free / used / total / swap MB parsed from the summary block at the bottom
/// of `dumpsys meminfo`. Returns `None` for fields the device didn't report.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct RamInfo {
    pub total_mb: Option<u64>,
    pub used_mb: Option<u64>,
    pub free_mb: Option<u64>,
    pub swap_mb: Option<u64>,
}

/// Parse the "Total RAM" / "Free RAM" / "Used RAM" / "ZRAM" lines from
/// `dumpsys meminfo` output. Values can be in KB (with commas) or MB
/// depending on Android version — we normalize to MB.
pub fn parse_meminfo_summary(meminfo: &str) -> RamInfo {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(Total RAM|Free RAM|Used RAM|ZRAM):\s*([\d,]+)([KkMm])?").unwrap()
    });

    let mut info = RamInfo::default();
    for line in meminfo.lines() {
        let Some(caps) = ROW.captures(line) else {
            continue;
        };
        let label = &caps[1];
        let value: u64 = caps[2].replace(',', "").parse().unwrap_or(0);
        let unit = caps.get(3).map(|m| m.as_str()).unwrap_or("K"); // dumpsys defaults to K
        let mb = match unit {
            "M" | "m" => value,
            _ => value / 1024,
        };
        match label {
            "Total RAM" => info.total_mb = Some(mb),
            "Free RAM" => info.free_mb = Some(mb),
            "Used RAM" => info.used_mb = Some(mb),
            "ZRAM" => info.swap_mb = Some(mb),
            _ => {}
        }
    }
    info
}

/// One selected reported temperature, with context from the same device report.
/// Limits are optional reported values, never universal CPU health thresholds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemperatureReading {
    pub celsius: f64,
    pub source: String,
    pub sensor_name: Option<String>,
    pub sensor_type: Option<String>,
    pub status: Option<u8>,
    pub throttling_c: Option<f64>,
    pub shutdown_c: Option<f64>,
}

fn current_celsius(value: f64) -> bool {
    // A plausibility range for a sensor reading; this is not a health grade.
    (10.0..120.0).contains(&value)
}

/// AOSP dumps cached entries before current HAL entries. Never compare their
/// temperatures or statuses: the current section is authoritative even if empty.
/// Cached-only dumps and older unsectioned formats retain an explicit fallback.
fn thermal_temperature_records(text: &str) -> (&str, &'static str) {
    static CURRENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?mi)^[ \t]*Current temperatures from HAL[ \t]*:[ \t]*").unwrap()
    });
    static CACHED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?mi)^[ \t]*Cached temperatures[ \t]*:[ \t]*").unwrap());
    static NEXT_SECTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?mi)^[ \t]*(?:Cached temperatures|HAL Ready|HAL connection|Thermal Status|Temperature thresholds|Current (?:temperatures|cooling devices|temperature thresholds) from HAL)[ \t]*:").unwrap()
    });
    let section = CURRENT
        .find(text)
        .map(|heading| (heading, "thermalservice_current"))
        .or_else(|| {
            CACHED
                .find(text)
                .map(|heading| (heading, "thermalservice_cached"))
        });
    let Some((heading, source)) = section else {
        return (text, "thermalservice");
    };
    let records = &text[heading.end()..];
    let end = NEXT_SECTION
        .find(records)
        .map_or(records.len(), |next| next.start());
    (&records[..end], source)
}

/// The hottest readable reported Celsius sensor, not necessarily a CPU sensor.
/// Thermal HAL BCL types 6–8 report mV/mA/percent, and must not become °C.
pub fn parse_thermal_reading(text: &str) -> Option<TemperatureReading> {
    static RECORD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\bTemperature\{[^}]*\}|(?m)^[^{}\n]*(?:mValue=|temp=)[^{}\n]*$").unwrap()
    });
    static VALUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:mValue=|temp=)([+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)(?:[,}\s]|$)")
            .unwrap()
    });
    static TYPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:mType|type)=([^,\s}]+)").unwrap());
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?:mName|name)=("[^"]*"|[^,}\n]+)"#).unwrap());
    static STATUS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"mStatus=(\d+)(?:[,}\s]|$)").unwrap());
    let mut hottest: Option<TemperatureReading> = None;
    let (records, source) = thermal_temperature_records(text);
    for record in RECORD.find_iter(records) {
        let record = record.as_str();
        let Some(value) = VALUE
            .captures(record)
            .and_then(|c| c[1].parse::<f64>().ok())
        else {
            continue;
        };
        if !current_celsius(value) {
            continue;
        }
        let raw_type = TYPE.captures(record).map(|c| c[1].to_string());
        if matches!(
            raw_type.as_deref(),
            Some("6" | "7" | "8" | "BCL_VOLTAGE" | "BCL_CURRENT" | "BCL_PERCENTAGE")
        ) {
            continue;
        }
        let sensor_type = raw_type.map(|kind| match kind.as_str() {
            "0" => "CPU".to_string(),
            "1" => "GPU".to_string(),
            "2" => "Battery".to_string(),
            "3" => "Skin".to_string(),
            "4" => "USB port".to_string(),
            "5" => "Power amplifier".to_string(),
            "9" => "NPU".to_string(),
            _ => kind,
        });
        if hottest
            .as_ref()
            .is_some_and(|current| current.celsius >= value)
        {
            continue;
        }
        hottest = Some(TemperatureReading {
            celsius: value,
            source: source.to_string(),
            sensor_name: NAME
                .captures(record)
                .map(|c| c[1].trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty()),
            sensor_type,
            status: STATUS
                .captures(record)
                .and_then(|c| c[1].parse::<u8>().ok())
                .filter(|s| *s <= 6),
            throttling_c: None,
            shutdown_c: None,
        });
    }
    hottest
}

/// Legacy scalar retained for desktop/report compatibility.
pub fn parse_thermal_max_celsius(text: &str) -> Option<f64> {
    parse_thermal_reading(text).map(|reading| reading.celsius)
}

/// The framework-wide status is distinct from the selected sensor's status.
pub fn parse_thermal_status(text: &str) -> Option<u8> {
    static STATUS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?mi)^\s*Thermal Status:\s*([0-6])\s*$").unwrap());
    STATUS.captures(text).and_then(|c| c[1].parse().ok())
}

fn temperature_array(text: &str, label: &str) -> Option<Vec<Option<f64>>> {
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix(label))?;
    let (values, _) = line.trim().strip_prefix('[')?.split_once(']')?;
    if values.trim().is_empty() {
        return Some(Vec::new());
    }
    // Keep missing/nonfinite slots: dropping them would misalign sensor limits.
    Some(
        values
            .split(',')
            .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect(),
    )
}

/// Current CPU/GPU arrays only. Limits are paired by family and index only when
/// their array lengths match; a missing/NaN slot must never borrow a neighbour.
pub fn parse_hardware_properties_reading(text: &str) -> Option<TemperatureReading> {
    let mut hottest: Option<TemperatureReading> = None;
    for kind in ["CPU", "GPU"] {
        let Some(values) = temperature_array(text, &format!("{kind} temperatures:")) else {
            continue;
        };
        let throttle = temperature_array(text, &format!("{kind} throttling temperatures:"));
        let shutdown = temperature_array(text, &format!("{kind} shutdown temperatures:"));
        let limit = |limits: &Option<Vec<Option<f64>>>, index: usize| -> Option<f64> {
            limits
                .as_ref()
                .filter(|limits| limits.len() == values.len())
                .and_then(|limits| limits[index])
                .filter(|value| *value > 0.0)
        };
        for (index, value) in values.iter().enumerate() {
            let Some(value) = value.filter(|v| current_celsius(*v)) else {
                continue;
            };
            if hottest
                .as_ref()
                .is_some_and(|reading| reading.celsius >= value)
            {
                continue;
            }
            hottest = Some(TemperatureReading {
                celsius: value,
                source: "hardware_properties".to_string(),
                sensor_name: Some(format!("{kind} temperatures[{index}]")),
                sensor_type: Some(kind.to_string()),
                status: None,
                throttling_c: limit(&throttle, index),
                shutdown_c: limit(&shutdown, index),
            });
        }
    }
    hottest
}

/// Legacy scalar retained for desktop/report compatibility.
pub fn parse_hardware_properties_temp(text: &str) -> Option<f64> {
    parse_hardware_properties_reading(text).map(|reading| reading.celsius)
}

/// Disk usage parsed from `df -h /data`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageInfo {
    /// Raw "size" column (e.g. "11G").
    pub total: Option<String>,
    pub used: Option<String>,
    pub available: Option<String>,
    /// Percentage as a u8 (0-100).
    pub used_percent: Option<u8>,
}

/// Parse `df -h /data` output. Expected shape:
/// ```text
/// Filesystem  Size  Used  Avail  Use%  Mounted on
/// /dev/...    11G   6.4G  4.6G   60%   /data
/// ```
pub fn parse_storage_info(df_output: &str) -> StorageInfo {
    let mut info = StorageInfo::default();
    for line in df_output.lines() {
        if !line.contains("/data") {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        // Anchor on the `Use%` column (the token ending in `%`) rather than a
        // fixed offset. `df -h /data` renders as
        //   Filesystem  Size  Used  Avail  Use%  Mounted-on
        // but a long filesystem name wraps the row onto its own line, so the
        // data columns can start at index 0 or 1 depending on the device. The
        // `%` token is unambiguous; Size/Used/Avail are the three before it.
        let pct_idx = cols.iter().position(|c| c.ends_with('%'));
        let Some(p) = pct_idx else { continue };
        if p < 3 {
            continue;
        }
        info.total = Some(cols[p - 3].to_string());
        info.used = Some(cols[p - 2].to_string());
        info.available = Some(cols[p - 1].to_string());
        info.used_percent = cols[p].trim_end_matches('%').parse::<u8>().ok();
        break;
    }
    info
}

/// Current display mode parsed from `dumpsys display`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub resolution: Option<String>,
    pub refresh_hz: Option<f64>,
    /// Decoded HDR types from `mSupportedHdrTypes=[…]`; empty may mean unavailable.
    pub hdr_types: Vec<String>,
}

fn selected_display_record(dumpsys_display: &str) -> Option<&str> {
    // DisplayDeviceInfo.toString emits one line, including nested mode/HDR objects.
    let records: std::collections::BTreeSet<_> = dumpsys_display
        .lines()
        .filter_map(|line| line.split_once("DisplayDeviceInfo{"))
        .map(|(_, record)| record.trim())
        .collect();
    if records.is_empty() {
        return Some(dumpsys_display);
    }
    if records.len() == 1 {
        return records.first().copied();
    }
    let mut defaults = records.into_iter().filter(|record| {
        record
            .split(',')
            .any(|field| field.trim().trim_end_matches('}') == "FLAG_DEFAULT_DISPLAY")
    });
    let selected = defaults.next()?;
    // ALLOWED_TO_BE_DEFAULT_DISPLAY only indicates eligibility, not selection.
    defaults.next().is_none().then_some(selected)
}

/// Parse `dumpsys display` for the active display's resolution + refresh rate +
/// HDR capabilities. The active mode id is in DisplayDeviceInfo; supportedModes
/// maps id → {width, height, fps}.
pub fn parse_display_mode(dumpsys_display: &str) -> DisplayMode {
    let dumpsys_display = selected_display_record(dumpsys_display).unwrap_or("");
    static MODE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"modeId\s+(\d+)").unwrap());
    static MODE_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"id=(\d+),\s*width=(\d+),\s*height=(\d+),\s*fps=([\d.]+)").unwrap()
    });
    static HDR_TYPES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"mSupportedHdrTypes=\[([\d,\s]*)\]").unwrap());

    let active_id = MODE_ID
        .captures(dumpsys_display)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok());

    let mut resolution = None;
    let mut refresh_hz = None;
    if let Some(id) = active_id {
        for caps in MODE_ENTRY.captures_iter(dumpsys_display) {
            let mode_id: u32 = caps[1].parse().unwrap_or(0);
            if mode_id == id {
                let w: u32 = caps[2].parse().unwrap_or(0);
                let h: u32 = caps[3].parse().unwrap_or(0);
                let fps: f64 = caps[4].parse().unwrap_or(0.0);
                resolution = Some(format!("{w}x{h}"));
                refresh_hz = Some((fps * 100.0).round() / 100.0);
                break;
            }
        }
    }

    let mut hdr_types: Vec<String> = Vec::new();
    if let Some(caps) = HDR_TYPES.captures(dumpsys_display) {
        let raw = caps[1].trim();
        if !raw.is_empty() {
            for tok in raw.split(',') {
                let t = tok.trim();
                let name = match t {
                    "1" => Some("Dolby Vision"),
                    "2" => Some("HDR10"),
                    "3" => Some("HLG"),
                    "4" => Some("HDR10+"),
                    _ => None,
                };
                if let Some(n) = name {
                    hdr_types.push(n.to_string());
                }
            }
        }
    }

    DisplayMode {
        resolution,
        refresh_hz,
        hdr_types,
    }
}

/// Parse *every* mode from `dumpsys display`'s `supportedModes`, flagging the
/// active one.
///
/// `parse_display_mode` above answers "what is the panel doing right now" and
/// throws the rest away. The playback report needs the whole list instead —
/// whether a 23.976 Hz mode exists at all is what decides if 24p film can be
/// shown at its native cadence, and that mode is by definition not the active
/// one while the UI is on screen.
///
/// Duplicate (width, height, fps) triples are collapsed: a display commonly
/// advertises the same mode under several ids, and the caller cares about
/// distinct capabilities, not id count.
pub fn parse_display_modes(dumpsys_display: &str) -> Vec<crate::engine::media::DisplayModeEntry> {
    use crate::engine::media::DisplayModeEntry;
    let dumpsys_display = selected_display_record(dumpsys_display).unwrap_or("");

    static MODE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"modeId\s+(\d+)").unwrap());
    static MODE_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"id=(\d+),\s*width=(\d+),\s*height=(\d+),\s*fps=([\d.]+)").unwrap()
    });

    let active_id = MODE_ID
        .captures(dumpsys_display)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok());

    let mut out: Vec<DisplayModeEntry> = Vec::new();
    for caps in MODE_ENTRY.captures_iter(dumpsys_display) {
        let Ok(mode_id) = caps[1].parse::<u32>() else {
            continue;
        };
        let (Ok(width), Ok(height), Ok(fps)) = (
            caps[2].parse::<u32>(),
            caps[3].parse::<u32>(),
            caps[4].parse::<f64>(),
        ) else {
            continue;
        };
        let fps = (fps * 1000.0).round() / 1000.0;
        let active = Some(mode_id) == active_id;
        // Same capability under a second id: keep the entry, but let the
        // active flag win so the UI can still mark the running mode.
        if let Some(existing) = out
            .iter_mut()
            .find(|m| m.width == width && m.height == height && m.fps == fps)
        {
            existing.active |= active;
            continue;
        }
        out.push(DisplayModeEntry {
            width,
            height,
            fps,
            active,
        });
    }
    out.sort_by(|a, b| {
        (b.width, b.height).cmp(&(a.width, a.height)).then(
            b.fps
                .partial_cmp(&a.fps)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    out
}

/// Aggregate CPU counters from one `/proc/stat` sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuSample {
    /// Jiffies spent doing anything other than idle/iowait.
    pub busy: u64,
    /// Jiffies across every state, idle included.
    pub total: u64,
}

/// Parse the aggregate `cpu` line of `/proc/stat`.
///
/// Fields are: user nice system idle iowait irq softirq steal guest guest_nice.
/// `idle` and `iowait` (indices 3 and 4) count as not-busy; everything else is
/// busy. `guest` time is already included in `user`, so summing every field
/// would double-count it — the total stops at `steal`.
pub fn parse_proc_stat(proc_stat: &str) -> Option<CpuSample> {
    let line = proc_stat
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("cpu ") || *l == "cpu")?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(|v| v.parse::<u64>())
        .collect::<Result<_, _>>()
        .ok()?;
    if values.len() < 4 {
        return None;
    }
    let total = values
        .iter()
        .try_fold(0u64, |sum, value| sum.checked_add(*value))?;
    let idle = values[3].checked_add(values.get(4).copied().unwrap_or(0))?;
    Some(CpuSample {
        busy: total - idle,
        total,
    })
}

/// Byte counters for one network interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetSample {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// Keep interfaces separate: tunnel traffic can also appear on its physical link.
pub fn parse_net_dev(proc_net_dev: &str) -> std::collections::BTreeMap<String, NetSample> {
    let mut samples = std::collections::BTreeMap::new();
    for line in proc_net_dev.lines() {
        let Some((iface, counters)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface.is_empty() || iface == "lo" || iface.contains(char::is_whitespace) {
            continue;
        }
        let fields: Vec<&str> = counters.split_whitespace().collect();
        // rx_bytes is field 0; tx_bytes is field 8.
        if fields.len() < 9 {
            continue;
        }
        let (Ok(rx), Ok(tx)) = (fields[0].parse::<u64>(), fields[8].parse::<u64>()) else {
            continue;
        };
        samples.insert(
            iface.to_string(),
            NetSample {
                rx_bytes: rx,
                tx_bytes: tx,
            },
        );
    }
    samples
}

/// Parse `dumpsys audio` for the first `Devices: <name>` row — the current
/// active output device. Returns the uppercased label (HDMI / BUILTIN_SPEAKER
/// / etc.) or `None` if the section isn't present.
pub fn parse_active_audio_device(dumpsys_audio: &str) -> Option<String> {
    static DEVICES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*Devices:\s*([A-Za-z0-9_\-]+)").unwrap());
    DEVICES
        .captures(dumpsys_audio)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_ascii_uppercase())
}

/// Whether `permission` is currently granted to a package, read from
/// `dumpsys package <pkg>`. The grant lives on a line like
/// `android.permission.RECORD_AUDIO: granted=true, flags=[ ... ]`. Returns
/// `None` if the permission isn't listed (package missing, or it doesn't
/// declare the permission) so callers can distinguish "revoked" from "absent".
pub fn parse_permission_granted(dumpsys_package: &str, permission: &str) -> Option<bool> {
    let needle = format!("{permission}: granted=");
    dumpsys_package.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(needle.as_str())?;
        Some(rest.starts_with("true"))
    })
}

/// The package of the selected keyboard, from
/// `settings get secure default_input_method`, which prints a component
/// (`com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME`)
/// or `null`. Anything that isn't a whole component (a well-formed package,
/// then a short `.Class` or fully qualified class name) is `None`: unknown,
/// not "no keyboard".
pub fn parse_default_input_method(settings_output: &str) -> Option<String> {
    let line = settings_output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    let (package, class) = line.split_once('/')?;
    (crate::engine::is_valid_package_name(package) && is_component_class(class))
        .then(|| package.to_string())
}

/// A component's class: `.Short` (relative to the package) or `a.b.Class`,
/// each dot-separated part a Java identifier (`$` for nested classes).
fn is_component_class(class: &str) -> bool {
    let name = class.strip_prefix('.').unwrap_or(class);
    !name.is_empty()
        && name.split('.').all(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        })
}

/// The package Android uses as WebView now, from `dumpsys webviewupdate`'s
/// `Current WebView package (name, version): (<package>, <version>)` line.
/// `None` when the line is missing or incomplete ("Current WebView package
/// is null", an error, a truncated read, an unfamiliar build).
pub fn parse_current_webview_package(dumpsys: &str) -> Option<String> {
    dumpsys.lines().find_map(|line| {
        let record = line
            .trim()
            .strip_prefix("Current WebView package (name, version):")?
            .trim()
            .strip_prefix('(')?
            .strip_suffix(')')?;
        let (package, version) = record.split_once(',')?;
        let package = package.trim();
        let version = version.trim();
        (crate::engine::is_valid_package_name(package)
            && !version.is_empty()
            && !version.contains(['(', ')', ',']))
        .then(|| package.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn reads_the_selected_keyboard_package() {
        let secure = include_str!("../../tests/fixtures/devices/shield-tv-pro/settings-secure.txt");
        let value = secure
            .lines()
            .find_map(|l| l.strip_prefix("default_input_method="))
            .unwrap();
        assert_eq!(
            parse_default_input_method(&format!("{value}\n")).as_deref(),
            Some("com.google.android.inputmethod.latin")
        );
        for valid in [
            "com.example.ime/.Service\n",
            "com.example.ime/com.example.ime.Service",
            "com.example.ime/.latin.LatinIME$Inner",
        ] {
            assert_eq!(
                parse_default_input_method(valid).as_deref(),
                Some("com.example.ime"),
                "{valid:?}"
            );
        }
        for unknown in [
            "null\n",
            "",
            "\n",
            "garbage",
            "bad name/.Svc",
            "com.example.ime/",
            "com.example.ime//",
            "com.example.ime/.",
            "com.example.ime/..Svc",
            "com.example.ime/Svc.",
            "com.example.ime/.Svc/extra",
            "com.example.ime/.1Svc",
            "com.example.ime/.Svc trailing",
            "/.Svc",
        ] {
            assert_eq!(parse_default_input_method(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn reads_the_current_webview_package() {
        // The shape AOSP's WebViewUpdateService prints. No device capture of
        // it is in the fixtures yet.
        let dumpsys = "Current WebView Update Service state\n  \
            Fallback logic enabled: false\n  \
            Multiprocess enabled: true\n  \
            Current WebView package (name, version): (com.google.android.webview, 83.0.4103.106)\n  \
            Minimum targetSdkVersion: 30\n";
        assert_eq!(
            parse_current_webview_package(dumpsys).as_deref(),
            Some("com.google.android.webview")
        );
        for unknown in [
            "Current WebView Update Service state\n  Current WebView package is null\n",
            "",
            "Can't find service: webviewupdate\n",
            "  Current WebView package (name, version): (, )\n",
            "  Current WebView package (name, version): (com.example.webview\n",
            "  Current WebView package (name, version): (com.example.webview, 1.0\n",
            "  Current WebView package (name, version): (com.example.webview)\n",
            "  Current WebView package (name, version): (com.example.webview, )\n",
            "  Current WebView package (name, version): com.example.webview, 1.0)\n",
        ] {
            assert_eq!(parse_current_webview_package(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn parses_permission_grant_state() {
        // Real `dumpsys package com.google.android.katniss` shape — the name
        // appears once on its own line, then again with the grant.
        let granted = "      android.permission.RECORD_AUDIO\n        \
            android.permission.RECORD_AUDIO: granted=true, flags=[ GRANTED_BY_DEFAULT ]";
        assert_eq!(
            parse_permission_granted(granted, "android.permission.RECORD_AUDIO"),
            Some(true)
        );
        let revoked =
            "        android.permission.RECORD_AUDIO: granted=false, flags=[ USER_FIXED ]";
        assert_eq!(
            parse_permission_granted(revoked, "android.permission.RECORD_AUDIO"),
            Some(false)
        );
        // Permission not present at all (or wrong package) → None.
        assert_eq!(
            parse_permission_granted("nothing here", "android.permission.RECORD_AUDIO"),
            None
        );
        // A bare name line without ": granted=" must not match.
        assert_eq!(
            parse_permission_granted(
                "      android.permission.RECORD_AUDIO",
                "android.permission.RECORD_AUDIO"
            ),
            None
        );
    }

    #[test]
    fn parses_usage_stats_last_used_and_never_opened() {
        let dump = r#"
      package=com.netflix.ninja totalTimeUsed="07:22" lastTimeUsed="2026-05-25 16:37:01" appLaunchCount=3 lastTimeStamp=1780669160342
      package=com.netflix.ninja totalTimeUsed="01:00" lastTimeUsed="2026-06-01 09:00:00" appLaunchCount=5 lastTimeStamp=1780669160342
      package=com.android.shell totalTimeUsed="00:00" lastTimeUsed="1969-12-31 18:00:00" appLaunchCount=0 lastTimeStamp=1780669160342
"#;
        let map = parse_usage_stats(dump);
        let netflix = map.get("com.netflix.ninja").expect("netflix present");
        // Keeps the most recent timestamp and the highest launch count across buckets.
        assert_eq!(netflix.last_used.as_deref(), Some("2026-06-01 09:00:00"));
        assert_eq!(netflix.launch_count, 5);
        let shell = map.get("com.android.shell").expect("shell present");
        assert_eq!(shell.last_used, None, "1969 epoch == never opened");
        assert_eq!(shell.launch_count, 0);
    }

    #[test]
    fn parses_ls_rows_including_spaced_names_and_symlinks() {
        let input = "total 64\n\
            drwxrwx--x 2 u0_a123 sdcard_rw 4096 2026-05-01 10:30 Download\n\
            -rw-rw---- 1 u0_a123 sdcard_rw 1048576 2026-05-02 11:00 movie trailer.mp4\n\
            lrwxrwxrwx 1 root root 11 2026-01-01 00:00 shortcut -> /sdcard/Download\n\
            ls: /sdcard/secret: Permission denied\n";
        let entries = parse_ls_output(input);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "Download");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "movie trailer.mp4");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size_bytes, 1_048_576);
        assert_eq!(entries[1].modified, "2026-05-02 11:00");
        assert_eq!(entries[2].name, "shortcut");
        assert!(entries[2].is_symlink);
    }

    #[test]
    fn ls_parse_returns_empty_on_error_output() {
        assert!(parse_ls_output("ls: /sdcard/nope: No such file or directory\n").is_empty());
        assert!(parse_ls_output("").is_empty());
    }

    #[test]
    fn parses_device_list_with_mixed_states() {
        let input = "List of devices attached\n\
            192.168.42.71:5555\tdevice\n\
            192.168.42.143:5555\tunauthorized\n\
            emulator-5554\tdevice\n\
            offline-host\toffline\n";
        let entries = parse_device_list(input);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].serial, "192.168.42.71:5555");
        assert_eq!(entries[0].status, DeviceStatus::Device);
        assert_eq!(entries[0].connection, ConnectionType::Network);
        assert_eq!(entries[1].status, DeviceStatus::Unauthorized);
        assert_eq!(entries[2].connection, ConnectionType::Usb);
        assert_eq!(entries[3].status, DeviceStatus::Offline);
    }

    #[test]
    fn parses_real_mdns_services_output() {
        // Captured verbatim from `adb mdns services` (platform-tools 37.0.0)
        // on a LAN with one Android 11+ TV and several legacy Shields.
        let input = "List of discovered mdns services\n\
            adb-58040DLCH005YV-jBeCEe\t_adb-tls-connect._tcp\t192.168.42.211:41541\n\
            adb-1321920044953\t_adb._tcp\t192.168.42.143:5555\n\
            adb-0323716101827\t_adb._tcp\t192.168.42.71:5555\n";
        let services = parse_mdns_services(input);

        assert_eq!(services.len(), 3);
        assert_eq!(services[0].instance, "adb-58040DLCH005YV-jBeCEe");
        assert_eq!(services[0].service, MDNS_SERVICE_CONNECT);
        assert_eq!(services[0].host, "192.168.42.211");
        // The whole point: a modern device is on a random port, not 5555.
        assert_eq!(services[0].port, 41541);
        assert_eq!(services[0].endpoint(), "192.168.42.211:41541");
        assert!(services[0].is_connectable());
        assert!(!services[0].is_pairing());
        assert_eq!(services[1].port, 5555);
        assert!(services[1].is_connectable());
    }

    #[test]
    fn pairing_service_is_not_offered_as_a_connect_endpoint() {
        // Connecting to the pairing port always fails. Keeping the two apart
        // is the whole of the #88 fix.
        let input = "List of discovered mdns services\n\
            adb-58040DLCH005YV-A1b2C3\t_adb-tls-pairing._tcp\t192.168.42.211:37199\n\
            adb-58040DLCH005YV-jBeCEe\t_adb-tls-connect._tcp\t192.168.42.211:41541\n";
        let services = parse_mdns_services(input);

        assert_eq!(services.len(), 2);
        assert!(services[0].is_pairing());
        assert!(!services[0].is_connectable());
        assert!(services[1].is_connectable());
        assert!(!services[1].is_pairing());
        // Same TV, different ports — neither may be substituted for the other.
        assert_eq!(services[0].host, services[1].host);
        assert_ne!(services[0].port, services[1].port);
        // Different suffixes, same embedded hardware serial.
        assert_ne!(services[0].instance, services[1].instance);
        assert_eq!(services[0].instance_serial(), Some("58040DLCH005YV"));
        assert_eq!(services[1].instance_serial(), Some("58040DLCH005YV"));
    }

    #[test]
    fn instance_serial_rejects_malformed_or_unknown_names() {
        assert_eq!(
            instance_serial("adb-58040DLCH005YV-jBeCEe"),
            Some("58040DLCH005YV")
        );
        assert_eq!(instance_serial("adb-AB-12-CD-x9"), Some("AB-12-CD"));
        assert_eq!(instance_serial("adb-unknown-jBeCEe"), None);
        assert_eq!(instance_serial("adb--jBeCEe"), None);
        assert_eq!(
            instance_serial("adb-1321920044953"),
            None,
            "legacy name has no suffix"
        );
        assert_eq!(instance_serial("adb-58040DLCH005YV-"), None);
        assert_eq!(instance_serial("Living Room TV"), None);
    }

    #[test]
    fn a_bracketed_ipv6_transport_is_a_network_connection() {
        let entries = parse_device_list(
            "List of devices attached\n\
             [fe80::1]:41541\tdevice\n\
             [fe80::1%en0]:41541\tunauthorized\n\
             0323220054321\tdevice\n",
        );
        assert_eq!(entries[0].connection, ConnectionType::Network);
        assert_eq!(entries[1].connection, ConnectionType::Network);
        assert_eq!(entries[2].connection, ConnectionType::Usb);
        assert!(is_network_endpoint("192.168.1.5:5555"));
        assert!(!is_network_endpoint("[not-an-ip]:5555"));
        assert!(!is_network_endpoint("[fe80::1]"));
    }

    #[test]
    fn ipv6_endpoint_is_bracketed_like_the_adb_transport_key() {
        let input = "List of discovered mdns services\n\
            adb-v6-x\t_adb-tls-connect._tcp\tfe80::1:41541\n";
        let services = parse_mdns_services(input);
        assert_eq!(services[0].endpoint(), "[fe80::1]:41541");
    }

    #[test]
    fn unparseable_mdns_rows_are_dropped_not_guessed() {
        let input = "List of discovered mdns services\n\
            \n\
            adb-missing-port\t_adb._tcp\t192.168.42.9\n\
            adb-bad-port\t_adb._tcp\t192.168.42.9:not-a-port\n\
            adb-zero-port\t_adb._tcp\t192.168.42.9:0\n\
            adb-no-host\t_adb._tcp\t:5555\n\
            adb-truncated\t_adb._tcp\n\
            some-printer\t_ipp._tcp\t192.168.42.50:631\n\
            adb-good\t_adb-tls-connect._tcp\t192.168.42.9:41541\n";
        let services = parse_mdns_services(input);

        assert_eq!(services.len(), 1);
        assert_eq!(services[0].instance, "adb-good");
        assert_eq!(services[0].port, 41541);
    }

    #[test]
    fn mdns_endpoint_keeps_an_ipv6_host_intact() {
        let input = "List of discovered mdns services\n\
            adb-v6\t_adb-tls-connect._tcp\tfe80::1c2d:3e4f:5a6b:7c8d:41541\n";
        let services = parse_mdns_services(input);

        assert_eq!(services.len(), 1);
        assert_eq!(services[0].host, "fe80::1c2d:3e4f:5a6b:7c8d");
        assert_eq!(services[0].port, 41541);
    }

    #[test]
    fn empty_mdns_output_is_not_an_error() {
        assert!(parse_mdns_services("List of discovered mdns services\n").is_empty());
        assert!(parse_mdns_services("").is_empty());
    }

    #[test]
    fn pair_output_names_the_device_only_with_a_usable_guid() {
        assert_eq!(
            pair_output_guid(
                "Successfully paired to 192.168.42.211:45439 [guid=adb-58040DLCH005YV-A1b2C3]\n"
            ),
            Some("adb-58040DLCH005YV-A1b2C3")
        );
        let too_long = format!(
            "Successfully paired to 1.2.3.4:5 [guid=adb-{}-x]",
            "S".repeat(60)
        );
        for unusable in [
            "Successfully paired to 192.168.42.211:45439\n",
            "Successfully paired to 192.168.42.211:45439 [guid=]\n",
            "Successfully paired to 192.168.42.211:45439 [guid=Living Room TV]\n",
            "Successfully paired to 192.168.42.211:45439 [guid=adb-SERIAL-x\n",
            too_long.as_str(),
        ] {
            assert_eq!(pair_output_guid(unusable), None, "{unusable}");
        }
        assert!(is_reportable_instance_name("adb-EMULATOR37X1X11X0-LgzOi6"));
        assert!(!is_reportable_instance_name("adb-SERIAL-é1"));
        assert!(!is_reportable_instance_name("adb-SERIAL\t-x"));
    }

    #[test]
    fn rendered_mdns_services_parse_back_unchanged() {
        let services = vec![
            MdnsService {
                instance: "adb-58040DLCH005YV-jBeCEe".into(),
                service: MDNS_SERVICE_CONNECT.into(),
                host: "192.168.42.211".into(),
                port: 41541,
            },
            MdnsService {
                instance: "adb-58040DLCH005YV-A1b2C3".into(),
                service: MDNS_SERVICE_PAIRING.into(),
                host: "192.168.42.211".into(),
                port: 37199,
            },
            MdnsService {
                instance: "adb-0323716101827".into(),
                service: MDNS_SERVICE_LEGACY.into(),
                host: "192.168.42.71".into(),
                port: 5555,
            },
            MdnsService {
                instance: "adb-V6SER-c2".into(),
                service: MDNS_SERVICE_CONNECT.into(),
                host: "[fe80::1%7]".into(),
                port: 41541,
            },
        ];
        let text = render_mdns_services(&services);
        assert!(text.starts_with("List of discovered mdns services\n"));
        assert_eq!(parse_mdns_services(&text), services);
        assert_eq!(
            parse_mdns_services(&text)[3].endpoint(),
            "[fe80::1%7]:41541"
        );

        let unprintable = MdnsService {
            instance: "Living Room TV".into(),
            ..services[0].clone()
        };
        assert_eq!(
            render_mdns_services(&[unprintable]),
            "List of discovered mdns services\n",
            "a name the columns cannot carry is left out, not split"
        );
        assert_eq!(
            render_mdns_services(&[]),
            "List of discovered mdns services\n"
        );
    }

    #[test]
    fn mdns_wireless_debugging_serial_is_network_not_usb() {
        // Android 11+ wireless debugging registers over mDNS; the serial is the
        // service name, not an ip:port. It must still classify as Network.
        let input = "List of devices attached\n\
            adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp\tdevice\n";
        let entries = parse_device_list(input);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].connection, ConnectionType::Network);
    }

    #[test]
    fn ignores_header_and_blank_lines() {
        let input = "List of devices attached\n\n\n";
        assert!(parse_device_list(input).is_empty());
    }

    #[test]
    fn parses_pm_list_packages_output() {
        let input = "package:com.foo\npackage:com.bar\npackage:com.baz\n";
        let pkgs = parse_installed_packages_output(input);
        assert_eq!(pkgs, vec!["com.foo", "com.bar", "com.baz"]);
    }

    #[test]
    fn pm_list_packages_skips_garbage_lines() {
        let input = "package:com.foo\nnot-a-package\npackage:com.bar\n";
        let pkgs = parse_installed_packages_output(input);
        assert_eq!(pkgs, vec!["com.foo", "com.bar"]);
    }

    #[test]
    fn parses_total_pss_section_and_sums_per_package() {
        // Realistic-ish meminfo with multiple processes for one package.
        let input = "Total RAM: 3GB\n\n\
            Total PSS by process:\n\
              845,500K: com.plexapp.android (pid 1234)\n\
              193,300K: com.spauldhaliwal.dispatch:worker (pid 2345)\n\
              116,800K: com.spauldhaliwal.dispatch (pid 3456)\n\
              121,800K: com.Funimation.FunimationNow.androidtv (pid 4567)\n\n\
            Some other section we don't care about\n";
        let map = parse_dumpsys_meminfo(input);
        // Plex: single process
        assert!((map["com.plexapp.android"] - 825.7).abs() < 0.2);
        // Dispatch: sum of worker + main (193,300 + 116,800 = 310,100 K = ~302.8 MB)
        assert!((map["com.spauldhaliwal.dispatch"] - 302.8).abs() < 0.2);
        assert!(map.contains_key("com.Funimation.FunimationNow.androidtv"));
    }

    #[test]
    fn meminfo_returns_empty_when_section_missing() {
        assert!(parse_dumpsys_meminfo("nothing useful here").is_empty());
    }

    /// `dumpsys meminfo` from a Shield TV Pro (mdarcy, Android 11).
    const SHIELD_MEMINFO: &str = include_str!("../../tests/fixtures/shield-mdarcy-meminfo.txt");
    /// `top -b -n 1` from the same Shield, same session.
    const SHIELD_TOP: &str = include_str!("../../tests/fixtures/shield-mdarcy-top.txt");

    fn row<'a>(rows: &'a [ProcessMemory], process: &str) -> &'a ProcessMemory {
        rows.iter()
            .find(|r| r.process == process)
            .unwrap_or_else(|| panic!("no row for {process}"))
    }

    #[test]
    fn real_meminfo_keeps_every_row_with_its_full_name_and_pid() {
        let rows = parse_pss_by_process(SHIELD_MEMINFO);
        // Every line of the PSS section, and none from the RSS section above it.
        assert_eq!(rows.len(), 125);
        assert_eq!(
            rows[0].process,
            "vendor.nvidia.hardware.graphics.composer@2.0-service"
        );
        assert_eq!(rows[0].pid, Some(3405));
        assert_eq!(rows[0].kb, 251_612);

        let katniss = row(&rows, "com.google.android.katniss:interactor");
        assert_eq!(katniss.pid, Some(15826));
        // `(pid … / activities)` is metadata, not part of the name.
        assert_eq!(row(&rows, "com.android.vending").pid, Some(2110));
        assert_eq!(row(&rows, "system").pid, Some(3739));
        assert_eq!(
            row(&rows, "android.hardware.audio@6.0-service-msd").pid,
            Some(3376)
        );
        assert!(
            rows.iter().all(|r| r.pid.is_some()),
            "every Shield row has a pid"
        );
        // Both smbserver processes survive as separate rows.
        assert_eq!(row(&rows, "com.nvidia.shield.smbserver").pid, Some(15529));
        assert_eq!(
            row(&rows, "com.nvidia.shield.smbserver:sambaserver").pid,
            Some(28576)
        );
    }

    #[test]
    fn real_meminfo_package_map_never_trims_a_hal_into_a_package() {
        let map = parse_dumpsys_meminfo(SHIELD_MEMINFO);
        // `foo@2.0-service` must not be cut at the `@` and filed as `foo`.
        assert!(!map.contains_key("vendor.nvidia.hardware.graphics.composer"));
        assert!(!map.contains_key("android.hardware.audio"));
        assert!(!map.keys().any(|k| k.contains('@') || k.contains(':')));
        // A `:subprocess` still counts towards the app that owns it.
        assert_eq!(map["com.nvidia.shield.smbserver"], kb_to_mb(8_434 + 6_491));
        assert_eq!(map["com.google.android.katniss"], kb_to_mb(85_413));
        assert!(!map.contains_key("system"));
    }

    #[test]
    fn path_named_processes_are_kept_not_dropped() {
        // Older builds name native daemons by path. Those rows must survive
        // even though the name doesn't start with a package character.
        let input = "Total PSS by process:\n\
                         40,112K: /system/bin/surfaceflinger (pid 312)\n\
                          1,234K: /vendor/bin/hw/android.hardware.audio@2.0-service (pid 400)\n\
                            512K: /init\n\n";
        let rows = parse_pss_by_process(input);
        assert_eq!(
            rows,
            vec![
                ProcessMemory {
                    process: "/system/bin/surfaceflinger".into(),
                    pid: Some(312),
                    kb: 40_112,
                },
                ProcessMemory {
                    process: "/vendor/bin/hw/android.hardware.audio@2.0-service".into(),
                    pid: Some(400),
                    kb: 1_234,
                },
                ProcessMemory {
                    process: "/init".into(),
                    pid: None,
                    kb: 512,
                },
            ]
        );
        assert!(rows
            .iter()
            .all(|r| package_for_process(&r.process).is_none()));
        assert!(parse_dumpsys_meminfo(input).is_empty());
    }

    #[test]
    fn package_for_process_strips_only_a_subprocess_suffix() {
        assert_eq!(
            package_for_process("com.netflix.ninja"),
            Some("com.netflix.ninja")
        );
        assert_eq!(
            package_for_process("com.google.android.katniss:interactor"),
            Some("com.google.android.katniss")
        );
        assert_eq!(package_for_process("com.foo:remote"), Some("com.foo"));
        for name in [
            "system",
            "zygote64",
            "surfaceflinger",
            "/system/bin/surfaceflinger",
            "android.hardware.audio@6.0-service-msd",
            "vendor.nvidia.hardware.graphics.composer@2.0-service",
            "android.hardware.drm@1.3-service.clearkey",
            "[kworker/u8:0]",
            ":remote",
            "com.foo:",
            "com.foo:bar baz",
            "1com.foo",
            "com..foo",
            "",
        ] {
            assert_eq!(package_for_process(name), None, "{name:?} is not a package");
        }
    }

    #[test]
    fn real_top_names_only_yield_candidates_of_package_shape() {
        // ARGS is the 12th column; its first word is the process name.
        let names: Vec<&str> = SHIELD_TOP
            .lines()
            .skip_while(|l| !l.trim_start().starts_with("PID "))
            .skip(1)
            .filter_map(|l| l.split_whitespace().nth(11))
            .collect();
        assert!(names.len() > 250, "top fixture rows: {}", names.len());
        for name in &names {
            if let Some(pkg) = package_for_process(name) {
                assert!(!pkg.contains(['@', '/', ':', '[', ']']), "{name} -> {pkg}");
                assert!(name.starts_with(pkg), "{name} -> {pkg}");
            }
        }
        assert!(names.contains(&"com.nvidia.irtuner:irtuner_service"));
        assert_eq!(
            package_for_process("com.nvidia.irtuner:irtuner_service"),
            Some("com.nvidia.irtuner")
        );
        assert!(names.contains(&"android.hardware.audio@6.0-service-msd"));
        assert!(names.iter().any(|n| n.starts_with("[kworker/")));
    }

    #[test]
    fn parses_display_mode_shield_4k60_hdr10() {
        // Distilled from a real Shield Android 11 dumpsys display.
        let input = r#"
DisplayDeviceInfo{"Built-in Screen": uniqueId="local:0", 3840 x 2160, modeId 20, defaultModeId 20, supportedModes [{id=1, width=3840, height=2160, fps=29.97003}, {id=20, width=3840, height=2160, fps=59.94006}], HdrCapabilities HdrCapabilities{mSupportedHdrTypes=[2], mMaxLuminance=500.0}, ...}
"#;
        let mode = parse_display_mode(input);
        assert_eq!(mode.resolution.as_deref(), Some("3840x2160"));
        assert_eq!(mode.refresh_hz, Some(59.94));
        assert_eq!(mode.hdr_types, vec!["HDR10"]);
    }

    #[test]
    fn parses_multiple_hdr_types() {
        let input = "modeId 1, supportedModes [{id=1, width=3840, height=2160, fps=60.0}], HdrCapabilities mSupportedHdrTypes=[1, 2, 4]";
        let mode = parse_display_mode(input);
        assert_eq!(mode.hdr_types, vec!["Dolby Vision", "HDR10", "HDR10+"]);
    }

    #[test]
    fn parses_every_display_mode_and_flags_the_active_one() {
        // Same shape as the real dumpsys, plus a 23.976 mode — the one the
        // playback report exists to find, and never the active one in practice.
        let input = r#"
DisplayDeviceInfo{"Built-in Screen": 3840 x 2160, modeId 20, defaultModeId 20, supportedModes [{id=1, width=3840, height=2160, fps=23.976023}, {id=2, width=3840, height=2160, fps=29.97003}, {id=20, width=3840, height=2160, fps=59.94006}], ...}
"#;
        let modes = parse_display_modes(input);
        assert_eq!(modes.len(), 3);
        // Sorted by resolution then fps, descending.
        assert_eq!(modes[0].fps, 59.94);
        assert_eq!(modes[2].fps, 23.976);
        assert!(modes[0].active);
        assert!(!modes[1].active && !modes[2].active);
        assert!(modes.iter().filter(|m| m.is_film_rate()).count() == 1);
    }

    #[test]
    fn duplicate_modes_collapse_but_keep_the_active_flag() {
        // The same capability advertised under two ids, the *second* of which
        // is the active one — the flag has to survive the merge.
        let input = "modeId 7, supportedModes [{id=3, width=1920, height=1080, fps=60.0}, \
                     {id=7, width=1920, height=1080, fps=60.0}]";
        let modes = parse_display_modes(input);
        assert_eq!(modes.len(), 1);
        assert!(modes[0].active);
    }

    #[test]
    fn display_modes_degrade_to_empty_rather_than_guessing() {
        assert!(parse_display_modes("").is_empty());
        assert!(parse_display_modes("no modes here").is_empty());
        // Modes present but no active id: every mode is reported, none active.
        let modes =
            parse_display_modes("supportedModes [{id=1, width=3840, height=2160, fps=24.0}]");
        assert_eq!(modes.len(), 1);
        assert!(!modes[0].active);
    }

    #[test]
    fn display_reports_scope_modes_and_hdr_to_the_same_default_record() {
        let input = concat!(
            "DisplayDeviceInfo{\"Auxiliary\": modeId 1, supportedModes [{id=1, width=1920, height=1080, fps=24.0}], HdrCapabilities{mSupportedHdrTypes=[1]}}\n",
            "  mInfo=DisplayDeviceInfo{\"Main\": modeId 1, supportedModes [{id=1, width=3840, height=2160, fps=60.0}], HdrCapabilities{mSupportedHdrTypes=[2]}, FLAG_DEFAULT_DISPLAY}\n",
            "Logical display modes [{id=1, width=1280, height=720, fps=24.0}]"
        );
        let active = parse_display_mode(input);
        assert_eq!(active.resolution.as_deref(), Some("3840x2160"));
        assert_eq!(active.refresh_hz, Some(60.0));
        assert_eq!(active.hdr_types, vec!["HDR10"]);
        let modes = parse_display_modes(input);
        assert_eq!(modes.len(), 1);
        assert!(modes[0].active);
        assert!(!modes[0].is_film_rate());
    }

    #[test]
    fn multiple_displays_without_a_unique_default_are_unavailable() {
        for flag in [
            "",
            ", FLAG_ALLOWED_TO_BE_DEFAULT_DISPLAY",
            ", FLAG_DEFAULT_DISPLAY",
        ] {
            let input = format!(
                "DisplayDeviceInfo{{\"One\": modeId 1, supportedModes [{{id=1, width=3840, height=2160, fps=60.0}}], HdrCapabilities{{mSupportedHdrTypes=[2]}}{flag}}}\n\
                 DisplayDeviceInfo{{\"Two\": modeId 1, supportedModes [{{id=1, width=1920, height=1080, fps=24.0}}]{flag}}}"
            );
            assert!(parse_display_modes(&input).is_empty());
            let active = parse_display_mode(&input);
            assert_eq!(active.resolution, None);
            assert_eq!(active.refresh_hz, None);
            assert!(active.hdr_types.is_empty());
        }
    }

    #[test]
    fn repeated_single_display_records_do_not_create_ambiguity() {
        let record = "DisplayDeviceInfo{\"Main\": modeId 1, supportedModes [{id=1, width=3840, height=2160, fps=60.0}], FLAG_ALLOWED_TO_BE_DEFAULT_DISPLAY}";
        let input = format!("{record}\n  mInfo={record}");
        assert_eq!(parse_display_modes(&input).len(), 1);
        assert_eq!(parse_display_mode(&input).refresh_hz, Some(60.0));
    }

    #[test]
    fn one_eligible_display_does_not_prove_the_current_default() {
        let input = concat!(
            "DisplayDeviceInfo{\"One\": modeId 1, supportedModes [{id=1, width=3840, height=2160, fps=60.0}], FLAG_ALLOWED_TO_BE_DEFAULT_DISPLAY}\n",
            "DisplayDeviceInfo{\"Two\": modeId 2, supportedModes [{id=2, width=1920, height=1080, fps=24.0}]}"
        );
        assert!(parse_display_modes(input).is_empty());
        assert_eq!(parse_display_mode(input).refresh_hz, None);
    }

    #[test]
    fn proc_stat_counts_iowait_as_idle() {
        // user nice system idle iowait irq softirq steal
        let sample =
            parse_proc_stat("cpu  100 20 30 700 50 5 5 0\ncpu0 1 2 3 4 5 6 7 8\n").unwrap();
        assert_eq!(sample.total, 910);
        // idle(700) + iowait(50) are not busy.
        assert_eq!(sample.busy, 160);
    }

    #[test]
    fn proc_stat_ignores_per_core_lines_and_missing_input() {
        // `cpu0` must not be mistaken for the aggregate `cpu` line.
        assert_eq!(parse_proc_stat("cpu0 1 2 3 4 5 6 7 8"), None);
        assert_eq!(parse_proc_stat(""), None);
        assert_eq!(parse_proc_stat("cpu 1 2"), None);
    }

    #[test]
    fn net_dev_preserves_interfaces_and_skips_loopback() {
        let input = "\
Inter-|   Receive                                                |  Transmit\n\
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n\
    lo: 999999    100    0    0    0     0          0         0  999999     100    0    0    0     0       0          0\n\
  eth0: 100000    500    0    0    0     0          0         0   20000     300    0    0    0     0       0          0\n\
 wlan0:  50000    250    0    0    0     0          0         0   10000     150    0    0    0     0       0          0\n";
        let samples = parse_net_dev(input);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples["eth0"].rx_bytes, 100_000);
        assert_eq!(samples["wlan0"].tx_bytes, 10_000);
    }

    #[test]
    fn net_dev_with_no_usable_interfaces_is_empty() {
        // Header only, loopback only, and garbage all mean "no reading" —
        // distinct from a real zero, which would misreport as idle traffic.
        assert!(parse_net_dev("").is_empty());
        assert!(parse_net_dev("Inter-|   Receive  |  Transmit").is_empty());
        assert!(parse_net_dev("    lo: 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16").is_empty());
        assert!(parse_net_dev("eth0: invalid 2 3 4 5 6 7 8 9").is_empty());
    }

    #[test]
    fn proc_stat_rejects_invalid_or_overflowing_counters() {
        assert_eq!(parse_proc_stat("cpu 1 bad 3 4"), None);
        assert_eq!(parse_proc_stat("cpu 18446744073709551615 1 0 0"), None);
    }

    #[test]
    fn parses_meminfo_summary_kb() {
        let input = "\
            Total PSS by process:\n\
              123K: com.foo\n\n\
            Total RAM: 2,946,720K (status normal)\n\
            Free RAM: 770,512K\n\
            Used RAM: 2,176,208K\n\
            ZRAM: 524,288K\n";
        let info = parse_meminfo_summary(input);
        assert_eq!(info.total_mb, Some(2877));
        assert_eq!(info.free_mb, Some(752));
        assert_eq!(info.used_mb, Some(2125));
        assert_eq!(info.swap_mb, Some(512));
    }

    #[test]
    fn thermal_current_hal_wins_equal_temperature_with_new_status() {
        let text = "Cached temperatures:\nTemperature{mValue=80, mType=0, mName=cpu0, mStatus=0}\nHAL Ready: true\nCurrent temperatures from HAL:\nTemperature{mValue=80, mType=0, mName=cpu0, mStatus=4}\nCurrent cooling devices from HAL:";
        let reading = parse_thermal_reading(text).unwrap();
        assert_eq!(reading.celsius, 80.0);
        assert_eq!(reading.status, Some(4));
        assert_eq!(reading.source, "thermalservice_current");
    }

    #[test]
    fn thermal_current_hal_wins_even_when_cache_is_hotter() {
        let text = "Cached temperatures:\nTemperature{mValue=100, mType=0, mName=cpu0, mStatus=5}\nHAL Ready: true\nCurrent temperatures from HAL:\nTemperature{mValue=70, mType=0, mName=cpu0, mStatus=1}\nCurrent cooling devices from HAL:";
        let reading = parse_thermal_reading(text).unwrap();
        assert_eq!(reading.celsius, 70.0);
        assert_eq!(reading.status, Some(1));
        assert_eq!(parse_thermal_max_celsius(text), Some(70.0));
    }

    #[test]
    fn thermal_empty_current_section_does_not_resurrect_cache_but_legacy_falls_back() {
        let cached = "Cached temperatures:\nTemperature{mValue=80, mType=0, mName=cpu0, mStatus=0}\nHAL Ready: false";
        assert_eq!(parse_thermal_max_celsius(cached), Some(80.0));
        assert_eq!(
            parse_thermal_reading(cached).unwrap().source,
            "thermalservice_cached"
        );
        let empty = format!("{cached}\nCurrent temperatures from HAL:\nCurrent cooling devices from HAL:\nTemperature{{mValue=99, mType=0, mName=not-a-temperature-section, mStatus=5}}");
        assert_eq!(parse_thermal_reading(&empty), None);
        assert_eq!(parse_thermal_max_celsius("mValue=42.0"), Some(42.0));
    }

    #[test]
    fn thermal_reading_preserves_sensor_context_and_excludes_non_celsius_objects() {
        let text = "Thermal Status: 3\n\
          Temperature{mValue=30.0, mType=0, mName=cpu0, mStatus=0}\n\
          Temperature{mValue=100.0, mType=1, mName=gpu0, mStatus=4}\n\
          Temperature{mValue=119.0, mType=8, mName=battery-percent, mStatus=5}\n\
          CoolingDevice{mValue=110, mType=0, mName=fan}\n\
          TemperatureThreshold{mValue=118, mType=0, mName=cpu-limit}";
        let reading = parse_thermal_reading(text).unwrap();
        assert_eq!(reading.celsius, 100.0);
        assert_eq!(reading.sensor_name.as_deref(), Some("gpu0"));
        assert_eq!(reading.sensor_type.as_deref(), Some("GPU"));
        assert_eq!(reading.status, Some(4));
        assert_eq!(parse_thermal_status(text), Some(3));
        assert_eq!(reading.throttling_c, None);
        assert_eq!(parse_thermal_max_celsius(text), Some(100.0));
    }

    #[test]
    fn thermal_unknown_context_and_invalid_status_never_become_cpu_or_normal() {
        let reading = parse_thermal_reading("mValue=42.0").unwrap();
        assert_eq!(reading.sensor_name, None);
        assert_eq!(reading.sensor_type, None);
        assert_eq!(reading.status, None);
        assert_eq!(parse_thermal_status("Thermal Status: 10"), None);
        assert_eq!(parse_thermal_status("Thermal Status: -1"), None);
        assert_eq!(parse_thermal_status("Thermal Status: 0"), Some(0));
        assert_eq!(
            parse_thermal_reading("mValue=NaN\nmValue=Infinity\nmValue=1e3\nmValue=32junk"),
            None
        );
        assert_eq!(
            parse_thermal_max_celsius("CPU: temp=3e1 type=CPU"),
            Some(30.0)
        );
        assert_eq!(
            parse_thermal_max_celsius("mValue=10\nmValue=119.9\nmValue=120"),
            Some(119.9)
        );
        let unknown =
            parse_thermal_reading("Temperature{mValue=40, mName=\"vendor,zone\", mStatus=99}")
                .unwrap();
        assert_eq!(unknown.sensor_name.as_deref(), Some("vendor,zone"));
        assert_eq!(unknown.status, None);
    }

    #[test]
    fn hardware_reading_pairs_limits_by_family_index_and_exact_length() {
        let reading = parse_hardware_properties_reading("CPU temperatures: [NaN, 100]\nCPU throttling temperatures: [70, 89]\nCPU shutdown temperatures: [102]\nGPU temperatures: [30]\nGPU throttling temperatures: [50]").unwrap();
        assert_eq!(reading.celsius, 100.0);
        assert_eq!(reading.sensor_name.as_deref(), Some("CPU temperatures[1]"));
        assert_eq!(reading.throttling_c, Some(89.0));
        assert_eq!(reading.shutdown_c, None);
        assert_eq!(reading.status, None);
        let gpu = parse_hardware_properties_reading("CPU temperatures: [40]\nCPU throttling temperatures: [89]\nGPU temperatures: [100]\nGPU throttling temperatures: []").unwrap();
        assert_eq!(gpu.sensor_type.as_deref(), Some("GPU"));
        assert_eq!(gpu.throttling_c, None);
        assert_eq!(
            parse_hardware_properties_reading(
                "CPU throttling temperatures: [89]\nCPU shutdown temperatures: [102]"
            ),
            None
        );
        let missing = parse_hardware_properties_reading("CPU temperatures: [30, 100]\nCPU throttling temperatures: [89, NaN]\nCPU shutdown temperatures: [102, -1]").unwrap();
        assert_eq!(missing.throttling_c, None);
        assert_eq!(missing.shutdown_c, None);
    }

    #[test]
    fn parses_thermal_max_temp() {
        let input = "Temperature{mValue=38.0, mType=0, mName=\"SKIN\"}\
                     Temperature{mValue=46.5, mType=0, mName=\"CPU\"}";
        assert_eq!(parse_thermal_max_celsius(input), Some(46.5));
    }

    #[test]
    fn parses_thermal_rejects_garbage_values() {
        let input = "mValue=999.0\nmValue=42.0";
        assert_eq!(parse_thermal_max_celsius(input), Some(42.0));
    }

    #[test]
    fn parses_hardware_properties_temp_from_cpu_and_gpu() {
        // Real Shield 2019 dumpsys hardware_properties shape — current temps,
        // ignoring throttling/shutdown limit lines.
        let input = "CPU temperatures: [32.0, 40.5, 32.0, 32.0]\n\
                     CPU throttling temperatures: [89.0, 89.0, 89.0, 89.0]\n\
                     CPU shutdown temperatures: [102.5, 102.5, 102.5, 102.5]\n\
                     GPU temperatures: [33.0]\n\
                     GPU throttling temperatures: [90.5]\n";
        // Max current reading is the 40.5 CPU core; limits are excluded.
        assert_eq!(parse_hardware_properties_temp(input), Some(40.5));
    }

    #[test]
    fn hardware_properties_temp_none_when_empty() {
        assert_eq!(
            parse_hardware_properties_temp("Battery temperatures: []"),
            None
        );
        assert_eq!(parse_hardware_properties_temp(""), None);
    }

    #[test]
    fn parses_df_data_storage() {
        let input = "\
            Filesystem    Size  Used  Avail  Use%  Mounted on\n\
            /dev/mmcblk0p35  11G  6.4G   4.6G  60%  /data\n";
        let info = parse_storage_info(input);
        assert_eq!(info.total.as_deref(), Some("11G"));
        assert_eq!(info.used.as_deref(), Some("6.4G"));
        assert_eq!(info.available.as_deref(), Some("4.6G"));
        assert_eq!(info.used_percent, Some(60));
    }

    #[test]
    fn parses_real_shield_df_output() {
        // Verbatim from a live Nvidia Shield: mount point is /data/user/0 (still
        // contains "/data"); non-wrapped row.
        let input = "\
            Filesystem            Size  Used Avail Use% Mounted on\n\
            /dev/block/mmcblk0p32  12G  3.7G  7.7G  33% /data/user/0\n";
        let info = parse_storage_info(input);
        assert_eq!(info.total.as_deref(), Some("12G"));
        assert_eq!(info.used.as_deref(), Some("3.7G"));
        assert_eq!(info.available.as_deref(), Some("7.7G"));
        assert_eq!(info.used_percent, Some(33));
    }

    #[test]
    fn parses_df_data_storage_when_filesystem_name_wraps() {
        // A long filesystem path wraps the row onto its own line — the data
        // columns then start at index 0. The %-anchored parse must still work.
        let input = "\
            Filesystem                        Size  Used  Avail  Use%  Mounted on\n\
            /dev/block/dm-9\n\
            113G   98G   15G  87%  /data\n";
        let info = parse_storage_info(input);
        assert_eq!(info.total.as_deref(), Some("113G"));
        assert_eq!(info.used.as_deref(), Some("98G"));
        assert_eq!(info.available.as_deref(), Some("15G"));
        assert_eq!(info.used_percent, Some(87));
    }

    #[test]
    fn display_mode_sdr_only_when_hdr_list_empty() {
        let input = "modeId 1, supportedModes [{id=1, width=1920, height=1080, fps=60.0}], HdrCapabilities mSupportedHdrTypes=[]";
        let mode = parse_display_mode(input);
        assert_eq!(mode.resolution.as_deref(), Some("1920x1080"));
        assert!(mode.hdr_types.is_empty());
    }

    #[test]
    fn parses_active_audio_device() {
        let input = "Audio routing:\n  Devices: hdmi\n  Streams: ...\n";
        assert_eq!(parse_active_audio_device(input).as_deref(), Some("HDMI"));
    }

    #[test]
    fn audio_device_missing_returns_none() {
        let input = "something completely unrelated";
        assert_eq!(parse_active_audio_device(input), None);
    }
}
