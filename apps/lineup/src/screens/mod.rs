//! Picks the way to read and set screens on this desktop. Hyprland and macOS keep their own code
//! in `hypr`. The others take the whole layout in one call.
#![cfg_attr(target_os = "macos", allow(dead_code))]

pub mod brightness;
pub mod edid;
pub mod gnome;
mod kde;
mod niri;
pub mod run;
mod sway;
mod wlr;
mod xrandr;

use std::sync::OnceLock;

use crate::hypr::model::Monitor;
use crate::layout::Setup;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Hyprland,
    Gnome,
    Kde,
    Sway,
    Niri,
    Wlr,
    X11,
    Mac,
}

/// What the desktop lets Lineup change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub scale: bool,
    pub rotate: bool,
    pub mirror: bool,
}

pub fn current() -> Backend {
    static B: OnceLock<Backend> = OnceLock::new();
    *B.get_or_init(detect)
}

fn detect() -> Backend {
    if cfg!(target_os = "macos") {
        return Backend::Mac;
    }
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    if let Some(b) = Backend::from_key(&var("LINEUP_BACKEND")) {
        return b;
    }
    pick(&var)
}

fn pick(var: &dyn Fn(&str) -> String) -> Backend {
    let desk = var("XDG_CURRENT_DESKTOP").to_ascii_uppercase();
    let has = |k: &str| !var(k).is_empty();
    if has("HYPRLAND_INSTANCE_SIGNATURE") || desk.contains("HYPRLAND") {
        Backend::Hyprland
    } else if has("SWAYSOCK") || desk.contains("SWAY") {
        Backend::Sway
    } else if has("NIRI_SOCKET") || desk.contains("NIRI") {
        Backend::Niri
    } else if desk.split(':').any(|d| matches!(d, "GNOME" | "UNITY" | "PANTHEON" | "GNOME-CLASSIC" | "GNOME-FLASHBACK")) {
        Backend::Gnome
    } else if desk.contains("KDE") {
        Backend::Kde
    } else if var("XDG_SESSION_TYPE") == "x11" || (!has("WAYLAND_DISPLAY") && has("DISPLAY")) {
        Backend::X11
    } else {
        Backend::Wlr
    }
}

/// Wayland transform names: normal, 90, 180, 270, flipped, flipped-90 and so on.
pub fn transform_name(t: u8) -> &'static str {
    ["normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"][(t & 7) as usize]
}

pub fn transform_of(s: &str) -> u8 {
    (0..8u8).find(|&t| transform_name(t) == s.trim()).unwrap_or(0)
}

impl Backend {
    fn from_key(s: &str) -> Option<Backend> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "hyprland" => Backend::Hyprland,
            "gnome" => Backend::Gnome,
            "kde" => Backend::Kde,
            "sway" => Backend::Sway,
            "niri" => Backend::Niri,
            "wlr" | "wlroots" => Backend::Wlr,
            "x11" | "xrandr" => Backend::X11,
            _ => return None,
        })
    }

    /// For messages: "Cannot reach GNOME".
    pub fn name(self) -> &'static str {
        match self {
            Backend::Hyprland => "Hyprland",
            Backend::Gnome => "GNOME",
            Backend::Kde => "KDE Plasma",
            Backend::Sway => "Sway",
            Backend::Niri => "niri",
            Backend::Wlr => "wlr-randr",
            Backend::X11 => "xrandr",
            Backend::Mac => "the screens",
        }
    }

    pub fn caps(self) -> Caps {
        match self {
            Backend::Hyprland | Backend::Gnome => Caps { scale: true, rotate: true, mirror: true },
            Backend::X11 => Caps { scale: false, rotate: true, mirror: true },
            Backend::Mac => Caps { scale: true, rotate: false, mirror: true },
            Backend::Kde | Backend::Sway | Backend::Niri | Backend::Wlr => Caps { scale: true, rotate: true, mirror: false },
        }
    }

    pub fn monitors(self) -> Result<Vec<Monitor>, String> {
        match self {
            Backend::Hyprland | Backend::Mac => crate::hypr::ctl::monitors(),
            Backend::Gnome => gnome::state().map(|s| s.monitors),
            Backend::Kde => kde::monitors(),
            Backend::Sway => sway::monitors(),
            Backend::Niri => niri::monitors(),
            Backend::Wlr => wlr::monitors(),
            Backend::X11 => xrandr::monitors(),
        }
    }

    /// Sends a whole layout, for desktops other than Hyprland and macOS.
    pub fn apply(self, setups: &[(String, Setup)], live: &[Monitor]) -> Result<(), String> {
        let setups = from_origin(setups);
        match self {
            Backend::Gnome => gnome::apply(&setups, gnome::TEMPORARY),
            Backend::Kde => kde::apply(&setups),
            Backend::Sway => sway::apply(&setups),
            Backend::Niri => niri::apply(&setups, live),
            Backend::Wlr => wlr::apply(&setups),
            Backend::X11 => xrandr::apply(&setups),
            Backend::Hyprland | Backend::Mac => Err("This desktop has its own apply step".into()),
        }
    }
}

/// GNOME refuses a layout whose top left corner is not 0,0. The others take it too.
pub fn from_origin(setups: &[(String, Setup)]) -> Vec<(String, Setup)> {
    let placed = setups.iter().filter(|(_, s)| s.placed());
    let min_x = placed.clone().map(|(_, s)| s.x).min().unwrap_or(0);
    let min_y = placed.map(|(_, s)| s.y).min().unwrap_or(0);
    setups
        .iter()
        .map(|(n, s)| {
            let mut s = s.clone();
            if s.placed() {
                s.x -= min_x;
                s.y -= min_y;
            }
            (n.clone(), s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_backend() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.to_string()).unwrap_or_default()
        };
        assert_eq!(pick(&env(&[("XDG_CURRENT_DESKTOP", "GNOME"), ("WAYLAND_DISPLAY", "wayland-0")])), Backend::Gnome);
        assert_eq!(pick(&env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")])), Backend::Gnome);
        assert_eq!(pick(&env(&[("XDG_CURRENT_DESKTOP", "KDE")])), Backend::Kde);
        assert_eq!(pick(&env(&[("XDG_CURRENT_DESKTOP", "XFCE"), ("DISPLAY", ":0")])), Backend::X11);
        assert_eq!(pick(&env(&[("XDG_CURRENT_DESKTOP", "labwc:wlroots"), ("WAYLAND_DISPLAY", "w")])), Backend::Wlr);
        assert_eq!(pick(&env(&[("HYPRLAND_INSTANCE_SIGNATURE", "x"), ("XDG_CURRENT_DESKTOP", "GNOME")])), Backend::Hyprland);
        assert_eq!(transform_of("flipped-90"), 5);
    }
}
