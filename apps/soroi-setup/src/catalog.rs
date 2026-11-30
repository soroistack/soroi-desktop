//! The Soroi Desktop apps that setup knows, and the Hyprland lines each one wants.

/// One line in the generated Hyprland file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hypr {
    /// Runs at Hyprland start. `proc` is the process name that shows it already runs.
    Start { cmd: &'static str, proc: &'static str },
    /// `keys` is "MODS + key", like Hyprland writes it.
    Bind { keys: &'static str, cmd: &'static str },
    /// A `hl.window_rule` table. `name` is the rule name, `body` the fields after it.
    Rule { name: &'static str, body: &'static str },
}

pub struct App {
    pub name: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    /// False while the app has no AUR package.
    pub aur: bool,
    pub hypr: &'static [Hypr],
    /// Setup the tool cannot do, printed at the end.
    pub note: Option<&'static str>,
}

impl App {
    pub fn package(&self) -> String {
        format!("soroi-{}-bin", self.name)
    }
}

pub const APPS: &[App] = &[
    App {
        name: "lookout",
        label: "Lookout",
        about: "System monitor",
        aur: true,
        hypr: &[Hypr::Bind { keys: "CTRL + SHIFT + Escape", cmd: "lookout" }],
        note: None,
    },
    App { name: "uplink", label: "Uplink", about: "Network manager", aur: true, hypr: &[], note: None },
    App { name: "earshot", label: "Earshot", about: "Volume control", aur: true, hypr: &[], note: None },
    App {
        name: "dayglass",
        label: "Dayglass",
        about: "Calendar popover for waybar",
        aur: true,
        hypr: &[Hypr::Rule {
            name: "dayglass-popover",
            body: "match = { class = \"^(dayglass)$\" },\n  float = true,\n  pin = true,\n  size = \"400 700\",\n  move = \"5 43\",",
        }],
        note: Some("Dayglass: `dayglass --hyprland` prints the waybar module for ~/.config/waybar/config.jsonc."),
    },
    App {
        name: "upkeep",
        label: "Upkeep",
        about: "Update manager for pacman and the AUR",
        aur: true,
        hypr: &[],
        note: None,
    },
    App { name: "headroom", label: "Headroom", about: "Disk usage", aur: true, hypr: &[], note: None },
    App {
        name: "beacon",
        label: "Beacon",
        about: "Keyboard launcher",
        aur: true,
        hypr: &[
            Hypr::Bind { keys: "SUPER + space", cmd: "beacon" },
            Hypr::Rule {
                name: "beacon",
                body: "match = { class = \"^(beacon)$\" },\n  pin = true,\n  stay_focused = true,\n  dim_around = true,",
            },
        ],
        note: None,
    },
    App {
        name: "backdrop",
        label: "Backdrop",
        about: "Wallpapers that change with the time of day",
        aur: true,
        hypr: &[
            Hypr::Start { cmd: "awww-daemon", proc: "awww-daemon" },
            Hypr::Start { cmd: "backdrop --daemon", proc: "backdrop" },
        ],
        note: None,
    },
    App {
        name: "burrow",
        label: "Burrow",
        about: "File browser",
        aur: true,
        hypr: &[Hypr::Bind { keys: "SUPER + E", cmd: "burrow" }],
        note: None,
    },
    App {
        name: "pinhole",
        label: "Pinhole",
        about: "Image viewer",
        aur: false,
        hypr: &[],
        note: Some(
            "Pinhole: run `xdg-mime default pinhole.desktop image/jpeg image/png image/gif image/webp` to open images with it.",
        ),
    },
    App {
        name: "latch",
        label: "Latch",
        about: "Lock screen",
        aur: true,
        hypr: &[Hypr::Bind { keys: "SUPER + L", cmd: "pidof latch || latch" }],
        note: Some("Latch: set `lock_cmd = pidof latch || latch` in ~/.config/hypr/hypridle.conf."),
    },
    App { name: "manifest", label: "Manifest", about: "Device manager", aur: true, hypr: &[], note: None },
    App { name: "lineup", label: "Lineup", about: "Display manager for Hyprland", aur: true, hypr: &[], note: None },
    App { name: "tailor", label: "Tailor", about: "Settings and appearance", aur: false, hypr: &[], note: None },
    App { name: "standby", label: "Standby", about: "Power and idle settings", aur: true, hypr: &[], note: None },
    App {
        name: "viewfinder",
        label: "Viewfinder",
        about: "Screenshots and recordings",
        aur: true,
        hypr: &[Hypr::Bind { keys: "Print", cmd: "viewfinder" }],
        note: None,
    },
    App {
        name: "tidings",
        label: "Tidings",
        about: "Notification center for dunst",
        aur: true,
        hypr: &[Hypr::Start { cmd: "tidings --record", proc: "tidings" }],
        note: None,
    },
    App {
        name: "soroi-notes",
        label: "Soroi Notes",
        about: "Soroi Notes in a native window",
        aur: false,
        hypr: &[],
        note: None,
    },
];

pub fn find(name: &str) -> Option<&'static App> {
    let n = name.trim().to_lowercase();
    APPS.iter().find(|a| a.name == n || a.label.to_lowercase() == n)
}

/// Theme keys from soroi-desktop-theme. A test keeps them in step with the crate.
pub const THEMES: &[(&str, &str)] = &[
    ("system", "System (follows the GTK theme)"),
    ("rose-pine", "Rosé Pine"),
    ("rose-pine-moon", "Rosé Pine Moon"),
    ("rose-pine-dawn", "Rosé Pine Dawn"),
    ("catppuccin-mocha", "Catppuccin Mocha"),
    ("catppuccin-latte", "Catppuccin Latte"),
    ("tokyo-night", "Tokyo Night"),
    ("gruvbox-dark", "Gruvbox Dark"),
    ("nord", "Nord"),
    ("dracula", "Dracula"),
];

/// The canonical key for a theme name. Accepts the short Rosé Pine names the apps accept.
pub fn theme_key(name: &str) -> Option<&'static str> {
    let n = match name.trim().to_lowercase().as_str() {
        "main" => "rose-pine".to_string(),
        "moon" => "rose-pine-moon".to_string(),
        "dawn" => "rose-pine-dawn".to_string(),
        other => other.to_string(),
    };
    THEMES.iter().find(|(k, _)| *k == n).map(|(k, _)| *k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroi_desktop_theme::{Choice, Palette};

    #[test]
    fn theme_keys_match_the_theme_crate() {
        let mut keys = vec![Choice::System.key()];
        keys.extend(Palette::ALL.iter().map(|p| p.key()));
        let ours: Vec<&str> = THEMES.iter().map(|(k, _)| *k).collect();
        assert_eq!(ours, keys);
        for k in ours {
            assert!(Choice::from_key(k).is_some(), "{k}");
        }
        assert_eq!(theme_key("Moon"), Some("rose-pine-moon"));
        assert_eq!(theme_key("neon"), None);
    }

    #[test]
    fn every_app_is_in_the_workspace() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for a in APPS {
            assert!(apps.join(a.name).join("Cargo.toml").exists(), "{}", a.name);
        }
    }
}
