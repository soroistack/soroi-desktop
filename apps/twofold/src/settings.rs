use std::path::PathBuf;

use soroi_desktop_theme::Choice;

/// The widths that W goes through. `None` is the width of the pane.
pub const WIDTHS: [Option<i32>; 7] = [None, Some(1920), Some(1440), Some(1280), Some(1024), Some(768), Some(390)];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Boxes around what changed.
    pub boxes: bool,
    /// A scroll on one side also scrolls the other.
    pub scroll_together: bool,
    /// How wide a page is laid out. A wider page than the pane is drawn smaller.
    pub width: Option<i32>,
    pub crash_reports: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Choice::System, boxes: true, scroll_together: true, width: Some(1280), crash_reports: true }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("twofold").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        Settings::parse(&path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
    }

    /// Unknown keys are skipped, so settings files from other versions still load.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "theme" => s.theme = Choice::from_key(value).unwrap_or(s.theme),
                "boxes" => s.boxes = value != "false",
                "scroll_together" => s.scroll_together = value != "false",
                "crash_reports" => s.crash_reports = value != "false",
                "width" => s.width = value.parse().ok().filter(|w| (240..=7680).contains(w)),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        let width = self.width.map_or("pane".into(), |w| w.to_string());
        let (theme, boxes, scroll, reports) =
            (self.theme.key(), self.boxes, self.scroll_together, self.crash_reports);
        let text = format!(
            "theme={theme}\nboxes={boxes}\nscroll_together={scroll}\nwidth={width}\ncrash_reports={reports}\n"
        );
        let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(&path, text)) {
            eprintln!("twofold: cannot save {}: {e}", path.display());
        }
    }
}
