use std::path::{Path, PathBuf};

use soroi_desktop_theme::{Choice, Palette};

/// Settings from ~/.config/latch/settings, one `key = value` per line.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash.
    pub crash_reports: bool,
    /// Empty means a plain background in the theme's base color.
    pub wallpaper: Option<PathBuf>,
    /// A text file with one quote per line. Empty means no quote.
    pub quotes: Option<PathBuf>,
    /// fontconfig patterns, as `fc-match` takes them. Empty means the bundled Geist.
    pub clock_font: String,
    pub quote_font: String,
    /// Empty means the first of latch, hyprlock, swaylock and login that has a file in /etc/pam.d.
    pub pam_service: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::Fixed(Palette::RosePine),
            crash_reports: true,
            wallpaper: None,
            quotes: None,
            clock_font: String::new(),
            quote_font: String::new(),
            pam_service: String::new(),
        }
    }
}

/// LATCH_SETTINGS points at another file, for screenshots and tests.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LATCH_SETTINGS") {
        return Some(PathBuf::from(p));
    }
    Some(dirs::config_dir()?.join("latch").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text, dirs::home_dir().as_deref())
    }

    /// Unknown keys, comments and bad lines are skipped.
    fn parse(text: &str, home: Option<&Path>) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "wallpaper" => s.wallpaper = expand(v, home),
                "quotes" => s.quotes = expand(v, home),
                "clock_font" if !v.is_empty() => s.clock_font = v.into(),
                "quote_font" if !v.is_empty() => s.quote_font = v.into(),
                "pam_service" => s.pam_service = v.into(),
                "crash_reports" => s.crash_reports = v != "false",
                _ => {}
            }
        }
        s
    }

    pub fn pam_service(&self) -> String {
        if !self.pam_service.is_empty() {
            return self.pam_service.clone();
        }
        // macOS ships a screensaver stack that checks the account password.
        ["latch", "hyprlock", "swaylock", "screensaver"]
            .into_iter()
            .find(|s| Path::new("/etc/pam.d").join(s).exists())
            .unwrap_or("login")
            .into()
    }

    pub fn palette(&self) -> soroi_desktop_theme::Theme {
        match self.theme {
            Choice::Fixed(p) => p.theme(),
            Choice::System => soroi_desktop_theme::detect_system().unwrap_or(Palette::RosePine).theme(),
        }
    }
}

fn expand(v: &str, home: Option<&Path>) -> Option<PathBuf> {
    if v.is_empty() {
        return None;
    }
    match (v.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => Some(home.join(rest)),
        _ => Some(PathBuf::from(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys_and_expands_home() {
        let s = Settings::parse(
            "# comment\nwallpaper = ~/w/current.jpg\nquotes=/q.md\ntheme = rose-pine-moon\nclock_font = Fira:bold\nnonsense\nother = 1\n",
            Some(Path::new("/home/u")),
        );
        assert_eq!(s.wallpaper, Some(PathBuf::from("/home/u/w/current.jpg")));
        assert_eq!(s.quotes, Some(PathBuf::from("/q.md")));
        assert_eq!(s.theme, Choice::Fixed(Palette::RosePineMoon));
        assert_eq!(s.clock_font, "Fira:bold");
        assert_eq!(s.quote_font, "");
    }

    #[test]
    fn empty_values_keep_defaults() {
        let s = Settings::parse("wallpaper =\nclock_font =\ntheme = nope\n", None);
        assert_eq!(s, Settings::default());
    }
}
