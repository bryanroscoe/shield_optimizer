//! Whether the Remote's volume keys can reach the TV or receiver. Pure: the
//! command layer runs the reads and hands their output here.
//!
//! The keys go to the streamer, which forwards them over HDMI-CEC only when CEC
//! volume control is on. A Shield whose remote controls volume by infrared has
//! it off: the remote's own IR blaster changes the volume, and nothing the app
//! sends can.

use serde::Serialize;

/// The reads [`parse_volume_route`] expects, in order. Every one is read-only.
pub const VOLUME_ROUTE_READS: [&str; 4] = [
    "getprop ro.hdmi.device_type",
    "settings get global hdmi_control_enabled",
    "settings get global hdmi_control_volume_control_enabled",
    "pm list packages -e com.nvidia.irtuner",
];

/// The Shield's own volume control setup, where the remote is switched between
/// infrared and HDMI-CEC.
pub const SHIELD_VOLUME_SETUP: &str =
    "am start -n com.nvidia.irtuner/.ui.activity.AvSystemControlSetupActivity";

/// HDMI-CEC logical device type for a playback device (a streamer).
const PLAYBACK_DEVICE: &str = "4";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VolumeRoute {
    /// A streamer that reported HDMI-CEC, or its volume control, as off. False
    /// whenever a value is unreadable or unset (unknown claims nothing), and on
    /// a TV panel, which adjusts its own speakers.
    pub cec_volume_off: bool,
    /// The Shield's volume control setup is installed and enabled.
    pub shield_setup: bool,
}

/// `sections` holds the stdout of each of [`VOLUME_ROUTE_READS`], empty for one
/// that failed.
pub fn parse_volume_route(sections: &[String]) -> VolumeRoute {
    let section = |i: usize| sections.get(i).map_or("", |s| s.trim());
    let streamer = section(0).split(',').any(|t| t.trim() == PLAYBACK_DEVICE);
    VolumeRoute {
        cec_volume_off: streamer && (section(1) == "0" || section(2) == "0"),
        shield_setup: section(3)
            .lines()
            .any(|l| l.trim() == "package:com.nvidia.irtuner"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn route(sections: [&str; 4]) -> VolumeRoute {
        parse_volume_route(&sections.map(str::to_string))
    }

    #[test]
    fn flags_a_streamer_that_reports_cec_volume_off() {
        // Read from a Shield whose remote controls a soundbar by infrared.
        assert_eq!(
            route(["4", "1", "0", "package:com.nvidia.irtuner"]),
            VolumeRoute {
                cec_volume_off: true,
                shield_setup: true
            }
        );
        assert_eq!(
            route(["4,5", "0", "null", ""]),
            VolumeRoute {
                cec_volume_off: true,
                shield_setup: false
            }
        );
    }

    #[test]
    fn claims_nothing_it_cannot_read() {
        for sections in [
            ["4", "1", "1", ""],
            ["4", "null", "null", ""],
            ["4", "", "", ""],
            // The device type didn't answer.
            ["", "0", "0", ""],
            // A TV panel turns its own speakers down whatever CEC says.
            ["0", "1", "0", ""],
            ["14", "0", "0", ""],
        ] {
            assert!(!route(sections).cec_volume_off, "{sections:?}");
        }
        assert!(!parse_volume_route(&[]).cec_volume_off);
        assert!(!route(["4", "1", "0", "package:com.nvidia.irtuner.extra"]).shield_setup);
    }
}
