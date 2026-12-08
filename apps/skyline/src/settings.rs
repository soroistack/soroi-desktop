use std::collections::HashMap;
use std::path::PathBuf;

use soroi_desktop_theme::{Choice, Palette};

/// The blocks the bar can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Module {
    Clock,
    Calendar,
    Workspaces,
    Window,
    Tray,
    Network,
    Battery,
    Backlight,
    Notifications,
    Volume,
    Updates,
}

impl Module {
    pub const ALL: [Module; 11] = [
        Module::Clock,
        Module::Calendar,
        Module::Workspaces,
        Module::Window,
        Module::Tray,
        Module::Network,
        Module::Battery,
        Module::Backlight,
        Module::Notifications,
        Module::Volume,
        Module::Updates,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Module::Clock => "clock",
            Module::Calendar => "calendar",
            Module::Workspaces => "workspaces",
            Module::Window => "window",
            Module::Tray => "tray",
            Module::Network => "network",
            Module::Battery => "battery",
            Module::Backlight => "backlight",
            Module::Notifications => "notifications",
            Module::Volume => "volume",
            Module::Updates => "updates",
        }
    }

    pub fn from_key(s: &str) -> Option<Module> {
        Module::ALL.into_iter().find(|m| m.key() == s)
    }
}

/// Modules that share one pill. A section is a list of groups.
pub type Group = Vec<Module>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    fn key(self) -> &'static str {
        match self {
            Button::Left => "click",
            Button::Middle => "middle_click",
            Button::Right => "right_click",
        }
    }
}

/// Settings from ~/.config/skyline/settings, one `key = value` per line.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash.
    pub crash_reports: bool,
    /// Output names (DP-1, eDP-1). Empty means every output.
    pub outputs: Vec<String>,
    pub bottom: bool,
    pub left: Vec<Group>,
    pub center: Vec<Group>,
    pub right: Vec<Group>,
    /// A chrono format string.
    pub clock_format: String,
    /// An installed font family. None uses the bundled Geist.
    pub font: Option<String>,
    /// Text size in logical pixels. Pills, icons and the bar height grow with it.
    pub font_size: f32,
    /// Commands for clicks, keyed by `<module>.<click|middle_click|right_click>`. Run with `sh -c`.
    pub commands: HashMap<String, String>,
}

const DEFAULT_LEFT: &str = "clock | calendar | workspaces";
const DEFAULT_CENTER: &str = "window";
const DEFAULT_RIGHT: &str = "tray | network battery | backlight | notifications volume updates";

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::Fixed(Palette::RosePine),
            crash_reports: true,
            outputs: Vec::new(),
            bottom: false,
            left: parse_section(DEFAULT_LEFT),
            center: parse_section(DEFAULT_CENTER),
            right: parse_section(DEFAULT_RIGHT),
            clock_format: "%A   %d. %B %Y   %H:%M:%S".into(),
            font: None,
            font_size: 16.0,
            commands: HashMap::new(),
        }
    }
}

/// SKYLINE_SETTINGS points at another file, for screenshots and tests.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SKYLINE_SETTINGS") {
        return Some(PathBuf::from(p));
    }
    Some(dirs::config_dir()?.join("skyline").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text)
    }

    /// Unknown keys, comments and bad lines are skipped.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "output" | "outputs" => {
                    s.outputs = v.split([',', ' ']).filter(|o| !o.is_empty()).map(String::from).collect()
                }
                "position" => s.bottom = v == "bottom",
                "crash_reports" => s.crash_reports = v != "false",
                "left" => s.left = parse_section(v),
                "center" => s.center = parse_section(v),
                "right" => s.right = parse_section(v),
                "clock_format" if !v.is_empty() => s.clock_format = v.into(),
                "font" => s.font = (!v.is_empty()).then(|| v.to_string()),
                "font_size" => {
                    if let Ok(n) = v.parse::<f32>()
                        && (8.0..=32.0).contains(&n)
                    {
                        s.font_size = n;
                    }
                }
                _ if k.contains('.') => {
                    s.commands.insert(k.into(), v.into());
                }
                _ => {}
            }
        }
        s
    }

    pub fn palette(&self) -> soroi_desktop_theme::Theme {
        match self.theme {
            Choice::Fixed(p) => p.theme(),
            Choice::System => soroi_desktop_theme::detect_system().unwrap_or(Palette::RosePine).theme(),
        }
    }

    /// The command for a click on a module. An empty value in the file turns the default off.
    pub fn command(&self, module: Module, button: Button) -> Option<String> {
        let key = format!("{}.{}", module.key(), button.key());
        if let Some(v) = self.commands.get(&key) {
            return (!v.is_empty()).then(|| v.clone());
        }
        default_command(module, button).map(String::from)
    }

    pub fn shows(&self, module: Module) -> bool {
        [&self.left, &self.center, &self.right].iter().any(|s| s.iter().flatten().any(|m| *m == module))
    }
}

/// A right click opens the module's Soroi Desktop app. A left click acts in the bar, except that the clock and the
/// event open the calendar popover.
fn default_command(module: Module, button: Button) -> Option<&'static str> {
    match (module, button) {
        (Module::Clock | Module::Calendar, Button::Left) => Some("dayglass --toggle"),
        (Module::Clock | Module::Calendar, Button::Right) => Some("dayglass --window"),
        (Module::Network, Button::Right) => Some("uplink"),
        (Module::Battery, Button::Right) => Some("standby"),
        (Module::Backlight, Button::Right) => Some("tailor --page display"),
        (Module::Volume, Button::Right) => Some("earshot"),
        (Module::Notifications, Button::Right) => Some("tidings"),
        (Module::Updates, Button::Right) => Some("upkeep --page updates"),
        _ => None,
    }
}

/// `a b | c` is two groups: a and b share a pill, c has its own.
fn parse_section(v: &str) -> Vec<Group> {
    v.split('|')
        .map(|g| g.split_whitespace().filter_map(Module::from_key).collect::<Group>())
        .filter(|g| !g.is_empty())
        .collect()
}

/// How `skyline` runs, from the command line.
pub struct Options {
    /// Only these outputs. Empty means the settings decide.
    pub outputs: Vec<String>,
    /// Fixed sample data and no sources, for screenshots.
    pub demo: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_matches_the_old_waybar() {
        let s = Settings::default();
        assert_eq!(s.left, vec![vec![Module::Clock], vec![Module::Calendar], vec![Module::Workspaces]]);
        assert_eq!(s.right[1], vec![Module::Network, Module::Battery]);
        assert_eq!(s.right[3], vec![Module::Notifications, Module::Volume, Module::Updates]);
    }

    #[test]
    fn parses_sections_outputs_and_commands() {
        let s = Settings::parse(
            "# c\nleft = workspaces nope | clock\nright =\noutput = DP-1, eDP-1\nposition = bottom\nvolume.right_click = pavucontrol\nnetwork.right_click =\ntheme = nord\n",
        );
        assert_eq!(s.left, vec![vec![Module::Workspaces], vec![Module::Clock]]);
        assert!(s.right.is_empty());
        assert_eq!(s.outputs, vec!["DP-1", "eDP-1"]);
        assert!(s.bottom);
        assert_eq!(s.command(Module::Volume, Button::Right).as_deref(), Some("pavucontrol"));
        assert_eq!(s.command(Module::Network, Button::Right), None);
        assert_eq!(s.command(Module::Updates, Button::Right).as_deref(), Some("upkeep --page updates"));
        assert_eq!(s.command(Module::Updates, Button::Left), None);
        assert_eq!(s.command(Module::Clock, Button::Right).as_deref(), Some("dayglass --window"));
        assert_eq!(s.theme, Choice::Fixed(Palette::Nord));
        assert!(!s.shows(Module::Tray));
    }

    #[test]
    fn font_size_ignores_bad_values() {
        assert_eq!(Settings::default().font_size, 16.0);
        assert_eq!(Settings::parse("font_size = 16.5").font_size, 16.5);
        assert_eq!(Settings::parse("font_size = big").font_size, 16.0);
        assert_eq!(Settings::parse("font_size = 100").font_size, 16.0);
    }
}
