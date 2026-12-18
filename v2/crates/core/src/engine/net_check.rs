//! Pure network diagnostic parser and single-verdict buffering analyzer.
//!
//! Zero I/O: takes raw stdout from `dumpsys wifi`, `ip route get`, `ping`, and
//! `settings get global private_dns_*` and produces structured measurements plus
//! a single plain-English culprit verdict.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Active transport kind inferred from the kernel route interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Ethernet,
    Wifi,
    Vpn,
    Other,
    Unknown,
}

/// Wi-Fi link telemetry parsed from `dumpsys wifi`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiInfo {
    pub rssi_dbm: i32,
    pub link_speed_mbps: Option<u32>,
    pub frequency_mhz: Option<u32>,
    pub band: Option<String>,
}

/// Summary of an ICMP `ping` probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PingStats {
    pub target: Option<String>,
    pub transmitted: u32,
    pub received: u32,
    pub loss_percent: f64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub mdev_ms: Option<f64>,
}

/// Hostname resolution check via `ping -c 1 -W 2 <host>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsProbe {
    pub host: String,
    pub resolved: bool,
    pub resolved_ip: Option<String>,
    pub error: Option<String>,
}

/// Visual severity for the single network verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictSeverity {
    Ok,
    Warn,
    Problem,
    Unknown,
}

/// Single primary culprit identified by the buffering check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkCulprit {
    NoRoute,
    PrivateDns,
    DnsFailure,
    WeakWifi,
    LocalNetwork,
    InternetPath,
    Healthy,
    Inconclusive,
}

/// Plain-English verdict explaining what the probes observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkVerdict {
    pub culprit: NetworkCulprit,
    pub severity: VerdictSeverity,
    pub headline: String,
    pub detail: String,
}

/// Raw command outputs handed from the ADB layer to the pure analyzer.
#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkCheckInput<'a> {
    pub wifi_output: &'a str,
    pub route_output: &'a str,
    pub gateway_ping_output: &'a str,
    pub internet_ping_output: &'a str,
    pub dns_ping_output: &'a str,
    pub private_dns_mode: Option<&'a str>,
    pub private_dns_specifier: Option<&'a str>,
}

/// Structured network diagnostic measurements and single culprit verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkCheckReport {
    pub connection: ConnectionKind,
    pub interface: Option<String>,
    pub gateway_ip: Option<String>,
    pub wifi: Option<WifiInfo>,
    pub gateway_ping: Option<PingStats>,
    pub internet_ping: Option<PingStats>,
    pub dns: DnsProbe,
    pub private_dns_mode: Option<String>,
    pub private_dns_specifier: Option<String>,
    pub verdict: NetworkVerdict,
}

/// Hostname used for the DNS resolution probe.
pub const DNS_PROBE_HOST: &str = "www.google.com";

fn frequency_band(mhz: u32) -> Option<&'static str> {
    match mhz {
        2400..=2500 => Some("2.4 GHz"),
        4900..=5925 => Some("5 GHz"),
        5926..=7125 => Some("6 GHz"),
        _ => None,
    }
}

/// Parse Wi-Fi RSSI, link speed, and frequency from `dumpsys wifi`.
///
/// Requires the `RSSI: -?\d+, Link speed` shape so historical log tags such as
/// `CMD_ONESHOT_RSSI_POLL` never produce false readings, and drops sentinel
/// values emitted when Wi-Fi is disconnected (`-127`, `Link speed: -1`).
pub fn parse_wifi_status(output: &str) -> Option<WifiInfo> {
    static STATUS_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"RSSI:\s*(-?\d+),\s*Link speed:\s*(-?\d+)").unwrap());
    static FREQ_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Frequency:\s*(\d+)").unwrap());
    static DISCONNECTED_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Supplicant state:\s*(?:DISCONNECTED|INACTIVE|SCANNING|INTERFACE_DISABLED)")
            .unwrap()
    });

    let parse_line = |line: &str| -> Option<WifiInfo> {
        if DISCONNECTED_RE.is_match(line) {
            return None;
        }
        let caps = STATUS_RE.captures(line)?;
        let rssi_dbm: i32 = caps[1].parse().ok()?;
        let link_speed: i32 = caps[2].parse().ok()?;
        if rssi_dbm <= -127 || rssi_dbm >= 0 || link_speed <= 0 {
            return None;
        }
        let frequency_mhz = FREQ_RE
            .captures(line)
            .and_then(|c| c[1].parse::<u32>().ok())
            .filter(|&f| f > 0);
        let band = frequency_mhz.and_then(frequency_band).map(str::to_string);
        Some(WifiInfo {
            rssi_dbm,
            link_speed_mbps: Some(link_speed as u32),
            frequency_mhz,
            band,
        })
    };

    output
        .lines()
        .filter(|line| line.contains("mWifiInfo"))
        .find_map(parse_line)
        .or_else(|| output.lines().find_map(parse_line))
}

fn classify_interface(iface: &str) -> ConnectionKind {
    let lower = iface.to_ascii_lowercase();
    if lower.starts_with("eth") || lower.starts_with("en") || lower.starts_with("usb") {
        ConnectionKind::Ethernet
    } else if lower.starts_with("wlan") || lower.starts_with("wifi") || lower.starts_with("wl") {
        ConnectionKind::Wifi
    } else if lower.starts_with("tun")
        || lower.starts_with("tap")
        || lower.starts_with("wg")
        || lower.starts_with("ppp")
    {
        ConnectionKind::Vpn
    } else {
        ConnectionKind::Other
    }
}

/// Extract `(connection_kind, interface, gateway_ip)` from `ip route get 1.1.1.1`.
pub fn parse_ip_route(output: &str) -> (ConnectionKind, Option<String>, Option<String>) {
    let line = output
        .lines()
        .map(str::trim)
        .find(|l| l.contains(" dev ") || l.starts_with("dev ") || l.contains(" via "));
    let Some(line) = line else {
        return (ConnectionKind::Unknown, None, None);
    };
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let after = |key: &str| -> Option<String> {
        tokens
            .windows(2)
            .find(|w| w[0] == key)
            .map(|w| w[1].to_string())
            .filter(|v| !v.is_empty())
    };
    let gateway = after("via");
    let interface = after("dev");
    let connection = interface
        .as_deref()
        .map(classify_interface)
        .unwrap_or(ConnectionKind::Unknown);
    (connection, interface, gateway)
}

/// Parse iputils or toybox/BSD `ping` summary and RTT statistics.
pub fn parse_ping_stats(output: &str) -> Option<PingStats> {
    static TARGET_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^PING\s+(\S+)\s+\(([^)\s]+)\)").unwrap());
    static SUMMARY_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\d+)\s+packets transmitted,\s+(\d+)\s+(?:packets\s+)?received(?:,.*?(\d+(?:\.\d+)?)%\s+packet loss)?").unwrap()
    });
    static RTT_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?:rtt|round-trip)\s+min/avg/max(?:/(?:mdev|stddev))?\s*=\s*(\d+(?:\.\d+)?)/(\d+(?:\.\d+)?)/(\d+(?:\.\d+)?)(?:/(\d+(?:\.\d+)?))?\s*ms",
        )
        .unwrap()
    });

    let caps = SUMMARY_RE.captures(output)?;
    let transmitted: u32 = caps[1].parse().ok()?;
    let received: u32 = caps[2].parse().ok()?;
    let loss_percent = caps
        .get(3)
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .unwrap_or_else(|| {
            if transmitted == 0 {
                100.0
            } else {
                ((transmitted.saturating_sub(received) as f64) / transmitted as f64) * 100.0
            }
        });
    let target = TARGET_RE.captures(output).map(|c| c[1].to_string());
    let (min_ms, avg_ms, max_ms, mdev_ms) = match RTT_RE.captures(output) {
        Some(rtt) => (
            rtt[1].parse().ok(),
            rtt[2].parse().ok(),
            rtt[3].parse().ok(),
            rtt.get(4).and_then(|m| m.as_str().parse().ok()),
        ),
        None => (None, None, None, None),
    };

    Some(PingStats {
        target,
        transmitted,
        received,
        loss_percent,
        min_ms,
        avg_ms,
        max_ms,
        mdev_ms,
    })
}

/// Parse whether DNS resolved `host` from `ping -c 1 -W 2 <host>`.
///
/// Even when ICMP replies are blocked or time out, ping printing `PING <host> (<ip>)`
/// proves the hostname resolved to an IP address.
pub fn parse_dns_probe(output: &str, host: &str) -> DnsProbe {
    static HEADER_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^PING\s+\S+\s+\(([^)\s]+)\)").unwrap());

    if let Some(caps) = HEADER_RE.captures(output) {
        return DnsProbe {
            host: host.to_string(),
            resolved: true,
            resolved_ip: Some(caps[1].to_string()),
            error: None,
        };
    }

    let error = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(200).collect());
    DnsProbe {
        host: host.to_string(),
        resolved: false,
        resolved_ip: None,
        error,
    }
}

fn clean_setting(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "null")
        .map(str::to_string)
}

fn wifi_is_weak_under_loss(wifi: &WifiInfo) -> bool {
    wifi.rssi_dbm <= -72
        || wifi.link_speed_mbps.is_some_and(|s| s <= 72)
        || (wifi.band.as_deref() == Some("2.4 GHz") && wifi.rssi_dbm <= -68)
}

fn wifi_is_weak_idle(wifi: &WifiInfo) -> bool {
    wifi.rssi_dbm <= -75 || wifi.link_speed_mbps.is_some_and(|s| s <= 54)
}

fn wifi_summary(wifi: &WifiInfo) -> String {
    let mut parts = vec![format!("{} dBm", wifi.rssi_dbm)];
    if let Some(speed) = wifi.link_speed_mbps {
        parts.push(format!("{speed} Mbps"));
    }
    if let Some(band) = &wifi.band {
        parts.push(band.clone());
    }
    parts.join(", ")
}

struct VerdictContext<'a> {
    connection: ConnectionKind,
    interface: Option<&'a str>,
    gateway_ip: Option<&'a str>,
    wifi: Option<&'a WifiInfo>,
    gateway_ping: Option<&'a PingStats>,
    internet_ping: Option<&'a PingStats>,
    dns: &'a DnsProbe,
    private_dns_mode: Option<&'a str>,
    private_dns_specifier: Option<&'a str>,
}

fn build_verdict(ctx: VerdictContext<'_>) -> NetworkVerdict {
    let VerdictContext {
        connection,
        interface,
        gateway_ip,
        wifi,
        gateway_ping,
        internet_ping,
        dns,
        private_dns_mode,
        private_dns_specifier,
    } = ctx;
    let gw_rx = gateway_ping.is_some_and(|p| p.received > 0);
    let inet_rx = internet_ping.is_some_and(|p| p.received > 0);

    if interface.is_none() && !gw_rx && !inet_rx && !dns.resolved {
        return NetworkVerdict {
            culprit: NetworkCulprit::NoRoute,
            severity: VerdictSeverity::Problem,
            headline: "No active network route on this TV".to_string(),
            detail: "The TV could not find an Ethernet, Wi-Fi, or VPN route to reach the internet. Check the TV's network settings or cable.".to_string(),
        };
    }

    if !dns.resolved && inet_rx {
        if private_dns_mode == Some("hostname") {
            if let Some(host) = private_dns_specifier {
                return NetworkVerdict {
                    culprit: NetworkCulprit::PrivateDns,
                    severity: VerdictSeverity::Problem,
                    headline: format!("Custom Private DNS ({host}) is blocking lookups"),
                    detail: format!(
                        "Direct internet traffic to 1.1.1.1 succeeded, but resolving {DNS_PROBE_HOST} failed while Private DNS is set to {host}. Switch Private DNS back to Automatic in Tweaks or TV Settings."
                    ),
                };
            }
        }
        return NetworkVerdict {
            culprit: NetworkCulprit::DnsFailure,
            severity: VerdictSeverity::Problem,
            headline: "DNS lookups are failing".to_string(),
            detail: format!(
                "Direct internet traffic to 1.1.1.1 succeeded, but resolving {DNS_PROBE_HOST} failed. Check your router DNS or Private DNS settings."
            ),
        };
    }

    if let Some(gw) = gateway_ping {
        let local_loss = gw.loss_percent > 0.0;
        let local_latency = gw.avg_ms.is_some_and(|a| a >= 50.0);
        let local_jitter = gw.mdev_ms.is_some_and(|m| m >= 25.0);
        if local_loss || local_latency || local_jitter {
            if connection == ConnectionKind::Wifi {
                if let Some(w) = wifi.filter(|w| wifi_is_weak_under_loss(w)) {
                    let metric = if local_loss {
                        format!("{:.0}% packet loss to the router", gw.loss_percent)
                    } else {
                        format!("{:.0} ms latency to the router", gw.avg_ms.unwrap_or(0.0))
                    };
                    return NetworkVerdict {
                        culprit: NetworkCulprit::WeakWifi,
                        severity: VerdictSeverity::Problem,
                        headline: format!("Weak Wi-Fi signal ({}) is dropping traffic", wifi_summary(w)),
                        detail: format!(
                            "The TV saw {metric} over Wi-Fi ({}). Move the router closer, switch to 5 GHz, or connect Ethernet.",
                            wifi_summary(w)
                        ),
                    };
                }
            }
            let gw_label = gateway_ip.unwrap_or("the router");
            let issue = if local_loss {
                format!("{:.0}% packet loss", gw.loss_percent)
            } else {
                format!("high latency ({:.0} ms avg)", gw.avg_ms.unwrap_or(0.0))
            };
            let iface_note = match connection {
                ConnectionKind::Ethernet => "over Ethernet".to_string(),
                ConnectionKind::Wifi => "on the local Wi-Fi link".to_string(),
                _ => interface
                    .map(|i| format!("on {i}"))
                    .unwrap_or_else(|| "on the local network".to_string()),
            };
            return NetworkVerdict {
                culprit: NetworkCulprit::LocalNetwork,
                severity: VerdictSeverity::Problem,
                headline: format!("Local network trouble between the TV and {gw_label}"),
                detail: format!(
                    "Pinging {gw_label} {iface_note} showed {issue}. Restart your router or check the cable/switch."
                ),
            };
        }
    }

    if let Some(inet) = internet_ping {
        if inet.loss_percent > 0.0 {
            return NetworkVerdict {
                culprit: NetworkCulprit::InternetPath,
                severity: VerdictSeverity::Problem,
                headline: format!(
                    "ISP or internet path is dropping {:.0}% of packets",
                    inet.loss_percent
                ),
                detail: "Your local link to the router is clean, so packet loss beyond the router points to your modem, ISP, or an active VPN.".to_string(),
            };
        }
        if inet.avg_ms.is_some_and(|a| a >= 100.0) || inet.mdev_ms.is_some_and(|m| m >= 40.0) {
            return NetworkVerdict {
                culprit: NetworkCulprit::InternetPath,
                severity: VerdictSeverity::Warn,
                headline: "High internet latency or jitter".to_string(),
                detail: format!(
                    "The local router link is clean, but reaching 1.1.1.1 averaged {:.0} ms. High latency or jitter outside your home can stall high-bitrate streams.",
                    inet.avg_ms.unwrap_or(0.0)
                ),
            };
        }
    } else if !dns.resolved && gw_rx {
        return NetworkVerdict {
            culprit: NetworkCulprit::InternetPath,
            severity: VerdictSeverity::Problem,
            headline: "Router is reachable, but internet is down".to_string(),
            detail: "The TV reached your router cleanly, but could not reach 1.1.1.1 or resolve hostnames. Check your modem or ISP connection.".to_string(),
        };
    }

    if connection == ConnectionKind::Wifi {
        if let Some(w) = wifi.filter(|w| wifi_is_weak_idle(w)) {
            return NetworkVerdict {
                culprit: NetworkCulprit::WeakWifi,
                severity: VerdictSeverity::Warn,
                headline: format!("Wi-Fi link is weak ({})", wifi_summary(w)),
                detail: "Test pings passed right now, but low signal or link speed leaves little headroom for 4K streaming and can drop during playback.".to_string(),
            };
        }
    }

    if internet_ping.is_some_and(|p| p.received > 0 && p.loss_percent == 0.0)
        && dns.resolved
        && (gateway_ping.is_none() || gateway_ping.is_some_and(|p| p.loss_percent == 0.0))
    {
        let transport = match (connection, wifi) {
            (ConnectionKind::Ethernet, _) => "Ethernet".to_string(),
            (ConnectionKind::Wifi, Some(w)) => format!("Wi-Fi ({})", wifi_summary(w)),
            (ConnectionKind::Wifi, None) => "Wi-Fi".to_string(),
            (ConnectionKind::Vpn, _) => "VPN tunnel".to_string(),
            _ => interface.unwrap_or("network").to_string(),
        };
        let latency = internet_ping
            .and_then(|p| p.avg_ms)
            .map(|ms| format!(" ({ms:.0} ms avg to 1.1.1.1)"))
            .unwrap_or_default();
        return NetworkVerdict {
            culprit: NetworkCulprit::Healthy,
            severity: VerdictSeverity::Ok,
            headline: "TV network path looks healthy".to_string(),
            detail: format!(
                "0% packet loss and working DNS over {transport}{latency}. If one app still buffers, check that streaming service or restart the app."
            ),
        };
    }

    NetworkVerdict {
        culprit: NetworkCulprit::Inconclusive,
        severity: VerdictSeverity::Unknown,
        headline: "Network check was inconclusive".to_string(),
        detail: "The TV did not return enough probe output to pinpoint a single cause. Retry the check or test another network.".to_string(),
    }
}

/// Analyze raw command outputs from the network batch and return structured
/// readings plus a single plain-English culprit verdict.
pub fn analyze_network_check(input: &NetworkCheckInput<'_>) -> NetworkCheckReport {
    let (connection, interface, gateway_ip) = parse_ip_route(input.route_output);
    let wifi = if connection == ConnectionKind::Ethernet {
        None
    } else {
        parse_wifi_status(input.wifi_output)
    };
    let gateway_ping = parse_ping_stats(input.gateway_ping_output);
    let internet_ping = parse_ping_stats(input.internet_ping_output);
    let dns = parse_dns_probe(input.dns_ping_output, DNS_PROBE_HOST);
    let private_dns_mode = clean_setting(input.private_dns_mode);
    let private_dns_specifier = clean_setting(input.private_dns_specifier);

    let verdict = build_verdict(VerdictContext {
        connection,
        interface: interface.as_deref(),
        gateway_ip: gateway_ip.as_deref(),
        wifi: wifi.as_ref(),
        gateway_ping: gateway_ping.as_ref(),
        internet_ping: internet_ping.as_ref(),
        dns: &dns,
        private_dns_mode: private_dns_mode.as_deref(),
        private_dns_specifier: private_dns_specifier.as_deref(),
    });

    NetworkCheckReport {
        connection,
        interface,
        gateway_ip,
        wifi,
        gateway_ping,
        internet_ping,
        dns,
        private_dns_mode,
        private_dns_specifier,
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALTHY_WIFI: &str = "\
2026-12-01T12:00:00.123 - CMD_ONESHOT_RSSI_POLL\n\
mWifiInfo SSID: \"LivingRoom\", BSSID: aa:bb:cc:dd:ee:ff, MAC: 02:00:00:00:00:00, Supplicant state: COMPLETED, RSSI: -52, Link speed: 866Mbps, Frequency: 5180MHz, Net ID: 0\n";

    const ROUTE_WIFI: &str =
        "1.1.1.1 via 192.168.1.1 dev wlan0 src 192.168.1.42 uid 2000 \n    cache \n";
    const ROUTE_ETH: &str =
        "1.1.1.1 via 192.168.1.1 dev eth0 src 192.168.1.10 uid 2000 \n    cache \n";

    const CLEAN_GW_PING: &str = "\
PING 192.168.1.1 (192.168.1.1) 56(84) bytes of data.\n\
64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=1.2 ms\n\
--- 192.168.1.1 ping statistics ---\n\
5 packets transmitted, 5 received, 0% packet loss, time 804ms\n\
rtt min/avg/max/mdev = 1.100/1.400/1.900/0.250 ms\n";

    const CLEAN_INET_PING: &str = "\
PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\
64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=12.4 ms\n\
--- 1.1.1.1 ping statistics ---\n\
5 packets transmitted, 5 received, 0% packet loss, time 810ms\n\
rtt min/avg/max/mdev = 11.000/13.500/15.200/1.100 ms\n";

    const CLEAN_DNS_PING: &str = "\
PING www.google.com (142.250.80.4) 56(84) bytes of data.\n\
64 bytes from 142.250.80.4: icmp_seq=1 ttl=115 time=14.1 ms\n\
--- www.google.com ping statistics ---\n\
1 packets transmitted, 1 received, 0% packet loss, time 0ms\n";

    #[test]
    fn healthy_wifi_ignores_oneshot_rssi_poll_noise() {
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: HEALTHY_WIFI,
            route_output: ROUTE_WIFI,
            gateway_ping_output: CLEAN_GW_PING,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: CLEAN_DNS_PING,
            private_dns_mode: Some("opportunistic"),
            private_dns_specifier: Some("null"),
        });
        assert_eq!(report.connection, ConnectionKind::Wifi);
        assert_eq!(report.interface.as_deref(), Some("wlan0"));
        assert_eq!(report.gateway_ip.as_deref(), Some("192.168.1.1"));
        let wifi = report.wifi.as_ref().unwrap();
        assert_eq!(wifi.rssi_dbm, -52);
        assert_eq!(wifi.link_speed_mbps, Some(866));
        assert_eq!(wifi.band.as_deref(), Some("5 GHz"));
        assert_eq!(report.private_dns_specifier, None);
        assert_eq!(report.verdict.culprit, NetworkCulprit::Healthy);
        assert_eq!(report.verdict.severity, VerdictSeverity::Ok);
    }

    #[test]
    fn ethernet_drops_disconnected_wifi_metrics_and_reports_healthy() {
        let disconnected_wifi = "mWifiInfo SSID: <unknown ssid>, Supplicant state: DISCONNECTED, RSSI: -127, Link speed: -1Mbps, Frequency: -1MHz";
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: disconnected_wifi,
            route_output: ROUTE_ETH,
            gateway_ping_output: CLEAN_GW_PING,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: CLEAN_DNS_PING,
            private_dns_mode: Some("off"),
            private_dns_specifier: None,
        });
        assert_eq!(report.connection, ConnectionKind::Ethernet);
        assert!(report.wifi.is_none());
        assert_eq!(report.verdict.culprit, NetworkCulprit::Healthy);
        assert!(report.verdict.detail.contains("Ethernet"));
    }

    #[test]
    fn weak_wifi_with_gateway_packet_loss_points_to_wifi() {
        let weak_wifi = "mWifiInfo SSID: \"Home\", Supplicant state: COMPLETED, RSSI: -79, Link speed: 39Mbps, Frequency: 2437MHz";
        let lossy_gw = "\
PING 192.168.1.1 (192.168.1.1) 56(84) bytes of data.\n\
--- 192.168.1.1 ping statistics ---\n\
5 packets transmitted, 3 received, 40% packet loss, time 804ms\n\
rtt min/avg/max/mdev = 12.0/45.0/90.0/28.0 ms\n";
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: weak_wifi,
            route_output: ROUTE_WIFI,
            gateway_ping_output: lossy_gw,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: CLEAN_DNS_PING,
            private_dns_mode: None,
            private_dns_specifier: None,
        });
        assert_eq!(report.verdict.culprit, NetworkCulprit::WeakWifi);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
        assert!(report.verdict.headline.contains("-79 dBm"));
    }

    #[test]
    fn router_packet_loss_over_ethernet_identifies_local_network() {
        let lossy_gw = "\
PING 192.168.1.1 (192.168.1.1) 56(84) bytes of data.\n\
--- 192.168.1.1 ping statistics ---\n\
5 packets transmitted, 3 received, 40% packet loss, time 804ms\n\
rtt min/avg/max/mdev = 1.0/2.0/3.0/0.5 ms\n";
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: HEALTHY_WIFI,
            route_output: ROUTE_ETH,
            gateway_ping_output: lossy_gw,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: CLEAN_DNS_PING,
            private_dns_mode: Some("off"),
            private_dns_specifier: None,
        });
        assert_eq!(report.verdict.culprit, NetworkCulprit::LocalNetwork);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
    }

    #[test]
    fn internet_packet_loss_with_clean_router_identifies_internet_path() {
        let lossy_inet = "\
PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\
--- 1.1.1.1 ping statistics ---\n\
5 packets transmitted, 2 received, 60% packet loss, time 810ms\n\
rtt min/avg/max/mdev = 25.0/32.0/41.0/4.5 ms\n";
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: HEALTHY_WIFI,
            route_output: ROUTE_WIFI,
            gateway_ping_output: CLEAN_GW_PING,
            internet_ping_output: lossy_inet,
            dns_ping_output: CLEAN_DNS_PING,
            private_dns_mode: Some("opportunistic"),
            private_dns_specifier: None,
        });
        assert_eq!(report.verdict.culprit, NetworkCulprit::InternetPath);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
    }

    #[test]
    fn dns_failure_with_working_1_1_1_1_identifies_dns_failure() {
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: HEALTHY_WIFI,
            route_output: ROUTE_WIFI,
            gateway_ping_output: CLEAN_GW_PING,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: "ping: unknown host www.google.com\n",
            private_dns_mode: Some("opportunistic"),
            private_dns_specifier: None,
        });
        assert!(!report.dns.resolved);
        assert_eq!(report.verdict.culprit, NetworkCulprit::DnsFailure);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
    }

    #[test]
    fn custom_private_dns_failure_points_to_private_dns_host() {
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: HEALTHY_WIFI,
            route_output: ROUTE_WIFI,
            gateway_ping_output: CLEAN_GW_PING,
            internet_ping_output: CLEAN_INET_PING,
            dns_ping_output: "ping: Temporary failure in name resolution\n",
            private_dns_mode: Some("hostname"),
            private_dns_specifier: Some("broken.dns.example"),
        });
        assert_eq!(report.verdict.culprit, NetworkCulprit::PrivateDns);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
        assert!(report.verdict.headline.contains("broken.dns.example"));
    }

    #[test]
    fn offline_device_reports_no_route() {
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: "",
            route_output: "RTNETLINK answers: Network is unreachable\n",
            gateway_ping_output: "",
            internet_ping_output: "connect: Network is unreachable\n",
            dns_ping_output: "ping: unknown host www.google.com\n",
            private_dns_mode: None,
            private_dns_specifier: None,
        });
        assert_eq!(report.verdict.culprit, NetworkCulprit::NoRoute);
        assert_eq!(report.verdict.severity, VerdictSeverity::Problem);
    }

    #[test]
    fn vpn_route_without_gateway_and_toybox_ping_format_parse_cleanly() {
        let toybox_inet = "\
PING 1.1.1.1 (1.1.1.1): 56 data bytes\n\
5 packets transmitted, 5 packets received, 0% packet loss\n\
round-trip min/avg/max = 18.1/21.4/24.8 ms\n";
        let dns_timeout_after_resolve = "\
PING www.google.com (142.250.80.4) 56(84) bytes of data.\n\
--- www.google.com ping statistics ---\n\
1 packets transmitted, 0 received, 100% packet loss, time 0ms\n";
        let report = analyze_network_check(&NetworkCheckInput {
            wifi_output: "",
            route_output: "1.1.1.1 dev tun0 table 1029 src 10.8.0.2 uid 2000\n",
            gateway_ping_output: "",
            internet_ping_output: toybox_inet,
            dns_ping_output: dns_timeout_after_resolve,
            private_dns_mode: Some("off"),
            private_dns_specifier: None,
        });
        assert_eq!(report.connection, ConnectionKind::Vpn);
        assert!(report.gateway_ip.is_none());
        assert!(report.dns.resolved);
        assert_eq!(report.dns.resolved_ip.as_deref(), Some("142.250.80.4"));
        assert_eq!(report.verdict.culprit, NetworkCulprit::Healthy);
    }
}
