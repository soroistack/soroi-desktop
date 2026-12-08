use std::path::PathBuf;

/// Settings from ~/.config/soroi-setup/settings, one `key = value` per line. Only you write the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Sends a report to Soroi Errors after a crash.
    pub crash_reports: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { crash_reports: true }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-setup").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text)
    }

    /// Unknown keys, comments and bad lines are skipped.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            if k.trim() == "crash_reports" {
                s.crash_reports = v.trim() != "false";
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_reports_are_on_unless_turned_off() {
        assert!(Settings::parse("").crash_reports);
        assert!(Settings::parse("crash_reports = true\nfoo=bar").crash_reports);
        assert!(!Settings::parse("crash_reports = false").crash_reports);
    }
}
