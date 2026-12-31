//! The Soroi Desktop apps that setup knows, where each one runs, and what it wants from the desktop.

/// Where an app or a line works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    Anywhere,
    /// Any desktop on a system with pacman or apt: Arch, Debian, Ubuntu.
    Packages,
    /// Wayland compositors with the wlroots protocols: layer shell, session lock, screencopy, data control.
    Wlroots,
    Hyprland,
    /// Linux only, for a helper that macOS does not need.
    Linux,
}

/// A window rule. Each desktop writes it in its own syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Floats a small pinned window at the top left, under the bar.
    Popover,
    /// Keeps a launcher above other windows.
    Launcher,
}

/// One thing setup adds to the desktop config.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// Runs when the session starts. `replaces` names programs that do the same job: setup never
    /// starts `cmd` next to one of them.
    Start { cmd: &'static str, on: Runs, replaces: &'static [&'static str] },
    /// `keys` is "MODS + key" with SUPER, CTRL, ALT and SHIFT, and an xkb key name.
    Bind { keys: &'static str, cmd: &'static str, on: Runs },
    /// `app` is the Wayland app id and the X11 class.
    Rule { app: &'static str, rule: Rule },
}

const fn start(cmd: &'static str) -> Wire {
    Wire::Start { cmd, on: Runs::Anywhere, replaces: &[] }
}

const fn bind(keys: &'static str, cmd: &'static str) -> Wire {
    Wire::Bind { keys, cmd, on: Runs::Anywhere }
}

pub struct App {
    pub name: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    /// False while the app has no AUR and .deb package.
    pub packaged: bool,
    pub runs: Runs,
    pub wire: &'static [Wire],
    /// Setup the tool cannot do, printed at the end on desktops that match `Runs`.
    pub note: Option<(Runs, &'static str)>,
}

impl App {
    /// The prebuilt AUR package. Notes keeps its soroi- prefix only once.
    pub fn package(&self) -> String {
        format!("soroi-{}-bin", self.name.trim_start_matches("soroi-"))
    }

    /// The Debian package name. soroi-setup keeps its name.
    pub fn deb_package(&self) -> String {
        format!("soroi-{}", self.name.trim_start_matches("soroi-"))
    }
}

pub const APPS: &[App] = &[
    App {
        name: "lookout",
        label: "Lookout",
        about: "System monitor",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[bind("CTRL + SHIFT + Escape", "lookout")],
        note: None,
    },
    App {
        name: "uplink",
        label: "Uplink",
        about: "Network manager",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "earshot",
        label: "Earshot",
        about: "Volume control",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "dayglass",
        label: "Dayglass",
        about: "Calendar popover",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[Wire::Rule { app: "dayglass", rule: Rule::Popover }],
        note: Some((
            Runs::Wlroots,
            "Dayglass: `dayglass --hyprland` prints the waybar module for ~/.config/waybar/config.jsonc.",
        )),
    },
    App {
        name: "upkeep",
        label: "Upkeep",
        about: "Update manager for pacman, the AUR and apt",
        packaged: true,
        runs: Runs::Packages,
        wire: &[],
        note: None,
    },
    App {
        name: "headroom",
        label: "Headroom",
        about: "Disk usage",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "beacon",
        label: "Beacon",
        about: "Keyboard launcher",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[
            bind("SUPER + space", "beacon"),
            Wire::Rule { app: "beacon", rule: Rule::Launcher },
            // The clipboard watcher uses wl-paste, which needs the data control protocol.
            Wire::Start { cmd: "beacon --clipboard-watch", on: Runs::Wlroots, replaces: &[] },
            Wire::Bind { keys: "SUPER + V", cmd: "beacon --clipboard", on: Runs::Wlroots },
        ],
        note: None,
    },
    App {
        name: "backdrop",
        label: "Backdrop",
        about: "Wallpapers, still or changing with the time of day",
        packaged: true,
        runs: Runs::Wlroots,
        wire: &[start("backdrop --daemon")],
        note: None,
    },
    App {
        name: "tether",
        label: "Tether",
        about: "Terminal",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: Some((Runs::Anywhere, "Tether: point your terminal shortcut at `tether`.")),
    },
    App {
        name: "burrow",
        label: "Burrow",
        about: "File browser",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[bind("SUPER + E", "burrow")],
        note: Some((Runs::Anywhere, "Burrow: run `burrow --install-portal` to make it the file chooser of your apps.")),
    },
    App {
        name: "pinhole",
        label: "Pinhole",
        about: "Image viewer",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: Some((
            Runs::Anywhere,
            "Pinhole: run `xdg-mime default pinhole.desktop image/jpeg image/png image/gif image/webp` to open images with it.",
        )),
    },
    App {
        name: "matinee",
        label: "Matinee",
        about: "Video player",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: Some((
            Runs::Anywhere,
            "Matinee: run `xdg-mime default matinee.desktop video/mp4 video/x-matroska video/webm video/quicktime` to open videos with it.",
        )),
    },
    App {
        name: "jukebox",
        label: "Jukebox",
        about: "A small player for Spotify Premium",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "swarm",
        label: "Swarm",
        about: "Torrents, with search and streaming into Matinee",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: Some((
            Runs::Anywhere,
            "Swarm: run `xdg-mime default swarm.desktop x-scheme-handler/magnet application/x-bittorrent` to open magnet links and .torrent files with it.",
        )),
    },
    App {
        name: "latch",
        label: "Latch",
        about: "Lock screen and password window",
        packaged: true,
        runs: Runs::Wlroots,
        wire: &[
            bind("SUPER + L", "pidof latch || latch"),
            Wire::Start {
                cmd: "latch-agent",
                on: Runs::Linux,
                replaces: &[
                    "polkit-kde-authentication-agent-1",
                    "polkit-gnome-authentication-agent-1",
                    "polkit-mate-authentication-agent-1",
                    "hyprpolkitagent",
                    "lxqt-policykit-agent",
                    "lxpolkit",
                    "xfce-polkit",
                    "soteria",
                ],
            },
        ],
        note: Some((
            Runs::Wlroots,
            "Latch: let your idle daemon lock with `pidof latch || latch` (hypridle: lock_cmd, swayidle: lock).",
        )),
    },
    App {
        name: "manifest",
        label: "Manifest",
        about: "Device manager",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "bough",
        label: "Bough",
        about: "Git graph",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "nib",
        label: "Nib",
        about: "minimal code editor with Vim keys, to review what AI agents write",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "roundtrip",
        label: "Roundtrip",
        about: "API client that your AI agent keeps up to date",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "moorings",
        label: "Moorings",
        about: "Dev servers that run on this computer",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "gangway",
        label: "Gangway",
        about: "SSH hosts, with a built-in client",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "mailroom",
        label: "Mailroom",
        about: "Catches test mail, like Mailpit",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
        note: None,
    },
    App {
        name: "lineup",
        label: "Lineup",
        about: "Display manager for Hyprland",
        packaged: true,
        runs: Runs::Hyprland,
        wire: &[],
        note: None,
    },
    App {
        name: "tailor",
        label: "Tailor",
        about: "Settings and appearance",
        packaged: true,
        runs: Runs::Hyprland,
        wire: &[],
        note: None,
    },
    App {
        name: "standby",
        label: "Standby",
        about: "Power and idle settings",
        packaged: true,
        runs: Runs::Hyprland,
        wire: &[],
        note: None,
    },
    App {
        name: "viewfinder",
        label: "Viewfinder",
        about: "Screenshots and recordings",
        packaged: true,
        runs: Runs::Wlroots,
        wire: &[bind("Print", "viewfinder")],
        note: None,
    },
    App {
        name: "tidings",
        label: "Tidings",
        about: "Notification popups and history",
        packaged: true,
        runs: Runs::Wlroots,
        wire: &[Wire::Start {
            cmd: "tidings daemon",
            on: Runs::Wlroots,
            replaces: &["dunst", "mako", "swaync", "fnott", "wired"],
        }],
        note: None,
    },
    App {
        name: "skyline",
        label: "Skyline",
        about: "Status bar",
        packaged: true,
        runs: Runs::Wlroots,
        wire: &[Wire::Start {
            cmd: "skyline",
            on: Runs::Wlroots,
            replaces: &["waybar", "ironbar", "eww", "ags", "swaybar"],
        }],
        note: None,
    },
    App {
        name: "soroi-notes",
        label: "Notes",
        about: "Notes on this computer, with optional Soroi sync",
        packaged: true,
        runs: Runs::Anywhere,
        wire: &[],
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
    fn aur_is_true_exactly_for_packaged_apps() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for a in APPS {
            let packaged = apps.join(a.name).join("packaging/aur-bin/PKGBUILD").exists();
            assert_eq!(a.packaged, packaged, "{}", a.name);
            assert_eq!(a.packaged, apps.join(a.name).join("packaging/deb/control").exists(), "{}", a.name);
        }
    }

    #[test]
    fn package_names_have_one_prefix() {
        let notes = find("notes").unwrap();
        assert_eq!(notes.package(), "soroi-notes-bin");
        assert_eq!(notes.deb_package(), "soroi-notes");
        assert_eq!(find("lookout").unwrap().package(), "soroi-lookout-bin");
    }

    #[test]
    fn every_app_is_in_the_workspace() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for a in APPS {
            assert!(apps.join(a.name).join("Cargo.toml").exists(), "{}", a.name);
        }
    }
}
