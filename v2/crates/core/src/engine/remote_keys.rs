//! Pure allowlisted remote key mappings.
//!
//! Shared between ADB input (`commands::input`) and Android TV Remote Protocol v2
//! so the frontend never sends arbitrary raw Android keycodes.

/// Allowlisted remote keys -> Android `KeyEvent` keycodes. Anything outside this
/// map is refused.
pub fn keycode_for(key: &str) -> Option<u32> {
    Some(match key {
        "up" => 19,
        "down" => 20,
        "left" => 21,
        "right" => 22,
        "select" => 23,
        "back" => 4,
        "home" => 3,
        "recents" => 187,
        "play_pause" => 85,
        "rewind" => 89,
        "fast_forward" => 90,
        "volume_up" => 24,
        "volume_down" => 25,
        "mute" => 164,
        "power" => 26,
        // WAKEUP (224) reliably turns the screen on; a plain D-pad press does
        // not wake a sleeping Android TV, and POWER (26) toggles (so it can
        // put an awake device back to sleep). Dedicated wake avoids that.
        "wakeup" => 224,
        "settings" => 176,
        "delete" => 67,
        "tab" => 61,
        "enter" => 66,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::keycode_for;

    #[test]
    fn maps_all_allowlisted_keys() {
        let expected = [
            ("up", 19),
            ("down", 20),
            ("left", 21),
            ("right", 22),
            ("select", 23),
            ("back", 4),
            ("home", 3),
            ("recents", 187),
            ("play_pause", 85),
            ("rewind", 89),
            ("fast_forward", 90),
            ("volume_up", 24),
            ("volume_down", 25),
            ("mute", 164),
            ("power", 26),
            ("wakeup", 224),
            ("settings", 176),
            ("delete", 67),
            ("tab", 61),
            ("enter", 66),
        ];
        for (name, code) in expected {
            assert_eq!(keycode_for(name), Some(code), "key={name}");
        }
    }

    #[test]
    fn rejects_unknown_empty_or_numeric_keys() {
        for bad in ["", "42", "176", "SETTINGS", "up ", "menu", "voice"] {
            assert_eq!(keycode_for(bad), None, "expected None for {bad:?}");
        }
    }
}
