//! macOS settings that a user may change without root: appearance, accent, key repeat, pointer and trackpad.
//! They live in the global `defaults` domain. Dark mode goes through System Events, so it applies at once.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Light,
    Dark,
    Auto,
}

/// AppleAccentColor values. None is Multicolor, where each app picks its own.
pub const ACCENTS: [(Option<i32>, &str, [u8; 3]); 9] = [
    (None, "Multicolor", [150, 150, 160]),
    (Some(4), "Blue", [0, 122, 255]),
    (Some(5), "Purple", [149, 61, 150]),
    (Some(6), "Pink", [247, 79, 158]),
    (Some(0), "Red", [224, 56, 62]),
    (Some(1), "Orange", [247, 130, 27]),
    (Some(2), "Yellow", [255, 199, 38]),
    (Some(3), "Green", [98, 186, 70]),
    (Some(-1), "Graphite", [140, 140, 140]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub look: Look,
    pub accent: Option<i32>,
    /// KeyRepeat and InitialKeyRepeat count steps of 15 ms.
    pub key_repeat: i32,
    pub initial_delay: i32,
    pub press_and_hold: bool,
    pub fn_keys: bool,
    pub mouse_speed: f32,
    pub trackpad_speed: f32,
    pub natural: bool,
    pub tap: bool,
}

impl Default for Prefs {
    /// The values a new Mac starts with.
    fn default() -> Self {
        Prefs {
            look: Look::Light,
            accent: None,
            key_repeat: 6,
            initial_delay: 25,
            press_and_hold: true,
            fn_keys: false,
            mouse_speed: 0.875,
            trackpad_speed: 1.0,
            natural: true,
            tap: false,
        }
    }
}

/// One setting to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Look,
    Accent,
    KeyRepeat,
    InitialDelay,
    PressAndHold,
    FnKeys,
    MouseSpeed,
    TrackpadSpeed,
    Natural,
    Tap,
}

/// `defaults read` prints booleans as 1 or 0.
pub fn bool_of(v: Option<&str>, default: bool) -> bool {
    v.map_or(default, |v| matches!(v, "1" | "true" | "YES"))
}

/// Builds the settings from a lookup of global `defaults` keys. Missing keys keep the macOS defaults.
pub fn from_lookup(get: impl Fn(&str) -> Option<String>, tap: Option<String>) -> Prefs {
    let d = Prefs::default();
    let int = |k: &str, def: i32| get(k).and_then(|v| v.parse().ok()).unwrap_or(def);
    let float = |k: &str, def: f32| get(k).and_then(|v| v.parse().ok()).unwrap_or(def);
    let look = if bool_of(get("AppleInterfaceStyleSwitchesAutomatically").as_deref(), false) {
        Look::Auto
    } else if get("AppleInterfaceStyle").as_deref() == Some("Dark") {
        Look::Dark
    } else {
        Look::Light
    };
    Prefs {
        look,
        accent: get("AppleAccentColor").and_then(|v| v.parse().ok()),
        key_repeat: int("KeyRepeat", d.key_repeat),
        initial_delay: int("InitialKeyRepeat", d.initial_delay),
        press_and_hold: bool_of(get("ApplePressAndHoldEnabled").as_deref(), d.press_and_hold),
        fn_keys: bool_of(get("com.apple.keyboard.fnState").as_deref(), d.fn_keys),
        mouse_speed: float("com.apple.mouse.scaling", d.mouse_speed),
        trackpad_speed: float("com.apple.trackpad.scaling", d.trackpad_speed),
        natural: bool_of(get("com.apple.swipescrolldirection").as_deref(), d.natural),
        tap: bool_of(tap.as_deref(), d.tap),
    }
}

#[cfg(target_os = "macos")]
mod live {
    use super::*;
    use soroi_desktop_mac::{defaults_read, defaults_write, osascript, run};

    const G: &str = "NSGlobalDomain";

    pub fn read() -> Prefs {
        from_lookup(|k| defaults_read(G, k), defaults_read("com.apple.AppleMultitouchTrackpad", "Clicking"))
    }

    fn b(on: bool) -> &'static str {
        if on { "true" } else { "false" }
    }

    pub fn write(f: Field, p: &Prefs) -> Result<(), String> {
        match f {
            Field::Look => {
                defaults_write(G, "AppleInterfaceStyleSwitchesAutomatically", "bool", b(p.look == Look::Auto))?;
                if p.look != Look::Auto {
                    let dark = b(p.look == Look::Dark);
                    osascript(&format!("tell application \"System Events\" to tell appearance preferences to set dark mode to {dark}"))?;
                }
                Ok(())
            }
            Field::Accent => match p.accent {
                Some(v) => defaults_write(G, "AppleAccentColor", "int", &v.to_string()),
                // Multicolor is the key missing. A missing key makes delete fail, which is fine.
                None => {
                    let _ = run("defaults", &["delete", G, "AppleAccentColor"]);
                    Ok(())
                }
            },
            Field::KeyRepeat => defaults_write(G, "KeyRepeat", "int", &p.key_repeat.to_string()),
            Field::InitialDelay => defaults_write(G, "InitialKeyRepeat", "int", &p.initial_delay.to_string()),
            Field::PressAndHold => defaults_write(G, "ApplePressAndHoldEnabled", "bool", b(p.press_and_hold)),
            Field::FnKeys => defaults_write(G, "com.apple.keyboard.fnState", "bool", b(p.fn_keys)),
            Field::MouseSpeed => defaults_write(G, "com.apple.mouse.scaling", "float", &format!("{:.3}", p.mouse_speed)),
            Field::TrackpadSpeed => defaults_write(G, "com.apple.trackpad.scaling", "float", &format!("{:.3}", p.trackpad_speed)),
            Field::Natural => defaults_write(G, "com.apple.swipescrolldirection", "bool", b(p.natural)),
            Field::Tap => {
                // The built-in and the Bluetooth trackpad keep the setting apart. Login windows read tapBehavior.
                defaults_write("com.apple.AppleMultitouchTrackpad", "Clicking", "bool", b(p.tap))?;
                defaults_write("com.apple.driver.AppleBluetoothMultitouch.trackpad", "Clicking", "bool", b(p.tap))?;
                run("defaults", &["-currentHost", "write", G, "com.apple.mouse.tapBehavior", "-int", if p.tap { "1" } else { "0" }]).map(|_| ())
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use live::{read, write};

#[cfg(not(target_os = "macos"))]
pub fn read() -> Prefs {
    Prefs::default()
}

#[cfg(not(target_os = "macos"))]
pub fn write(_f: Field, _p: &Prefs) -> Result<(), String> {
    Err("Only on macOS".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_defaults() {
        let get = |k: &str| match k {
            "AppleInterfaceStyle" => Some("Dark".to_string()),
            "AppleAccentColor" => Some("-1".to_string()),
            "KeyRepeat" => Some("2".to_string()),
            "com.apple.swipescrolldirection" => Some("0".to_string()),
            _ => None,
        };
        let p = from_lookup(get, Some("1".into()));
        assert_eq!(p.look, Look::Dark);
        assert_eq!(p.accent, Some(-1));
        assert_eq!((p.key_repeat, p.initial_delay), (2, 25));
        assert!(!p.natural && p.tap && p.press_and_hold);
    }

    #[test]
    fn auto_wins_over_dark() {
        let get = |k: &str| match k {
            "AppleInterfaceStyle" => Some("Dark".to_string()),
            "AppleInterfaceStyleSwitchesAutomatically" => Some("1".to_string()),
            _ => None,
        };
        assert_eq!(from_lookup(get, None).look, Look::Auto);
    }
}
