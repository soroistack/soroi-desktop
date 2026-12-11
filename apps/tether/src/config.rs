//! `~/.config/tether/tether.conf`, in Kitty's `key value` syntax. Kitty option names work as they
//! are, so the first run copies the options Tether knows from `kitty.conf`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::actions::{Action, Combo, DEFAULTS, parse_mods};
use crate::theme::{Choice, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Empty means Geist Mono, which ships with Tether.
    pub font_family: String,
    pub font_size: f32,
    pub ligatures: bool,
    pub theme: Choice,
    pub opacity: f32,
    /// Kitty's color options: `foreground`, `background`, `cursor`, `color0`..`color255`, ...
    pub colors: Vec<(String, [u8; 3])>,
    pub scrollback: usize,
    pub cursor: CursorShape,
    /// Seconds. 0 turns blinking off.
    pub blink: f32,
    pub stop_blink_after: f32,
    pub copy_on_select: bool,
    /// Points around the text of each pane.
    pub padding: f32,
    pub shell: Option<String>,
    pub shell_integration: bool,
    pub tab_bar_min_tabs: usize,
    pub bell: bool,
    pub keys: Vec<(Combo, Action)>,
    /// Lines the config could not read, for the settings page.
    pub errors: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        let mut c = Config {
            font_family: String::new(),
            font_size: 11.0,
            ligatures: true,
            theme: Choice::System,
            opacity: 1.0,
            colors: Vec::new(),
            scrollback: 10_000,
            cursor: CursorShape::Block,
            blink: 0.5,
            stop_blink_after: 15.0,
            copy_on_select: true,
            padding: 0.0,
            shell: None,
            shell_integration: true,
            tab_bar_min_tabs: 2,
            bell: false,
            keys: Vec::new(),
            errors: Vec::new(),
        };
        c.keys = default_keys((true, true, false, false));
        c
    }
}

fn default_keys(kitty_mod: (bool, bool, bool, bool)) -> Vec<(Combo, Action)> {
    DEFAULTS
        .iter()
        .filter_map(|(k, a)| Some((Combo::parse(k, kitty_mod)?, Action::parse(a)?)))
        .collect()
}

fn yes(v: &str) -> bool {
    matches!(
        v.to_ascii_lowercase().as_str(),
        "yes" | "y" | "true" | "1" | "on" | "clipboard"
    )
}

pub fn parse_color(v: &str) -> Option<[u8; 3]> {
    let h = v.trim().strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]),
        3 => Some([
            ((n >> 8) & 0xf) as u8 * 17,
            ((n >> 4) & 0xf) as u8 * 17,
            (n & 0xf) as u8 * 17,
        ]),
        _ => None,
    }
}

const COLOR_KEYS: [&str; 9] = [
    "foreground",
    "background",
    "cursor",
    "cursor_text_color",
    "selection_foreground",
    "selection_background",
    "url_color",
    "active_tab_background",
    "inactive_tab_background",
];

fn is_color_key(k: &str) -> bool {
    COLOR_KEYS.contains(&k)
        || k.strip_prefix("color")
            .and_then(|n| n.parse::<u16>().ok())
            .is_some_and(|n| n < 256)
}

impl Config {
    pub fn parse(text: &str, base: Option<&Path>) -> Config {
        let mut c = Config::default();
        let mut maps: Vec<(String, String)> = Vec::new();
        let mut kitty_mod = (true, true, false, false);
        let mut clear_all = false;
        let mut lines: Vec<String> = Vec::new();
        collect(text, base, 0, &mut lines);
        for raw in &lines {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (k, v) = line
                .split_once(char::is_whitespace)
                .map(|(k, v)| (k, v.trim()))
                .unwrap_or((line, ""));
            let num = || v.parse::<f32>().ok();
            match k {
                "font_family" => {
                    c.font_family = if v == "monospace" {
                        String::new()
                    } else {
                        v.to_string()
                    }
                }
                "font_size" => c.font_size = num().unwrap_or(c.font_size).clamp(4.0, 72.0),
                "disable_ligatures" => c.ligatures = v == "never",
                "ligatures" => c.ligatures = yes(v),
                "theme" => c.theme = Choice::from_key(v).unwrap_or(c.theme),
                "background_opacity" => c.opacity = num().unwrap_or(1.0).clamp(0.0, 1.0),
                "scrollback_lines" => {
                    // Kitty takes -1 for "unlimited". Tether keeps a large fixed history instead.
                    c.scrollback = v
                        .parse::<i64>()
                        .map(|n| {
                            if n < 0 {
                                200_000
                            } else {
                                n.min(1_000_000) as usize
                            }
                        })
                        .unwrap_or(c.scrollback)
                }
                "cursor_shape" => {
                    c.cursor = match v {
                        "beam" => CursorShape::Beam,
                        "underline" => CursorShape::Underline,
                        _ => CursorShape::Block,
                    }
                }
                "cursor_blink_interval" => {
                    let n = v
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<f32>().ok())
                        .unwrap_or(-1.0);
                    c.blink = if n < 0.0 { 0.5 } else { n };
                }
                "cursor_stop_blinking_after" => c.stop_blink_after = num().unwrap_or(15.0),
                "copy_on_select" => c.copy_on_select = yes(v),
                "window_padding_width" => {
                    c.padding = v
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(c.padding)
                }
                "shell" => c.shell = (v != "." && !v.is_empty()).then(|| v.to_string()),
                "shell_integration" => {
                    c.shell_integration = !v.split_whitespace().any(|w| w == "disabled")
                }
                "tab_bar_min_tabs" => c.tab_bar_min_tabs = v.parse().unwrap_or(2),
                "enable_audio_bell" => c.bell = yes(v),
                "kitty_mod" => kitty_mod = parse_mods(v),
                "clear_all_shortcuts" => clear_all = yes(v),
                "map" => {
                    if let Some((keys, action)) = v.split_once(char::is_whitespace) {
                        maps.push((keys.to_string(), action.trim().to_string()));
                    }
                }
                k if is_color_key(k) => match parse_color(v) {
                    Some(rgb) => c.colors.push((k.to_string(), rgb)),
                    None if v == "none" => {}
                    None => c.errors.push(format!("{k}: not a color: {v}")),
                },
                _ => {}
            }
        }
        c.keys = if clear_all {
            Vec::new()
        } else {
            default_keys(kitty_mod)
        };
        for (keys, action) in maps {
            // Kitty's multi-key sequences (`ctrl+x>ctrl+y`) are not supported.
            if keys.contains('>') {
                continue;
            }
            let Some(combo) = Combo::parse(&keys, kitty_mod) else {
                c.errors.push(format!("map: unknown key {keys}"));
                continue;
            };
            c.keys.retain(|(k, _)| *k != combo);
            match Action::parse(&action) {
                Some(a) => c.keys.push((combo, a)),
                None if action.is_empty() => {}
                None => c
                    .errors
                    .push(format!("map {keys}: unknown action {action}")),
            }
        }
        c
    }

    #[cfg(test)]
    pub fn color(&self, key: &str) -> Option<[u8; 3]> {
        self.colors
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, c)| *c)
    }

    pub fn load() -> Config {
        let Some(path) = path() else {
            return Config::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text, path.parent()),
            Err(_) => Config::default(),
        }
    }
}

/// Reads `include` lines, like Kitty. Themes often live in an included file.
fn collect(text: &str, base: Option<&Path>, depth: u8, out: &mut Vec<String>) {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t
            .strip_prefix("include ")
            .or_else(|| t.strip_prefix("globinclude "))
        {
            if depth > 4 {
                continue;
            }
            let file = expand(rest.trim(), base);
            if let Ok(inner) = std::fs::read_to_string(&file) {
                collect(&inner, file.parent(), depth + 1, out);
            }
            continue;
        }
        out.push(line.to_string());
    }
}

fn expand(p: &str, base: Option<&Path>) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    let pb = PathBuf::from(p);
    match base {
        Some(b) if pb.is_relative() => b.join(pb),
        _ => pb,
    }
}

pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("TETHER_CONFIG") {
        return Some(PathBuf::from(p));
    }
    Some(dirs::config_dir()?.join("tether").join("tether.conf"))
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}

const HEADER: &str =
    "# Tether config. Kitty's option names and syntax: one `option value` per line.
# Tether reloads this file when it changes. Ctrl+Shift+P opens the command palette.
#
# font_family       Geist Mono (built in) or any installed monospace font
# font_size         11
# theme             system, rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
#                   catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
# background_opacity 1.0
# cursor_shape      block, beam or underline
# copy_on_select    yes
# map kitty_mod+t   new_tab
";

/// Options that the first run takes over from `kitty.conf`.
const IMPORT: [&str; 16] = [
    "font_family",
    "font_size",
    "disable_ligatures",
    "background_opacity",
    "scrollback_lines",
    "cursor_shape",
    "cursor_blink_interval",
    "cursor_stop_blinking_after",
    "copy_on_select",
    "window_padding_width",
    "shell",
    "shell_integration",
    "tab_bar_min_tabs",
    "enable_audio_bell",
    "kitty_mod",
    "clear_all_shortcuts",
];

/// The text of a new config: the known options from `kitty.conf`, includes resolved.
pub fn import_kitty(kitty: &str, base: Option<&Path>) -> String {
    let mut lines = Vec::new();
    collect(kitty, base, 0, &mut lines);
    let mut out = String::from(HEADER);
    out.push_str("\n# Taken from kitty.conf on the first run.\n");
    for l in lines {
        let t = l.trim();
        let key = t.split_whitespace().next().unwrap_or("");
        if IMPORT.contains(&key) || key == "map" || is_color_key(key) {
            out.push_str(t);
            out.push('\n');
        }
    }
    out
}

/// Writes the config on the first run: from `kitty.conf` when there is one.
pub fn first_run() {
    let Some(path) = path() else { return };
    if path.exists() {
        return;
    }
    let kitty = dirs::config_dir().map(|d| d.join("kitty").join("kitty.conf"));
    let text = match kitty.as_ref().and_then(|k| std::fs::read_to_string(k).ok()) {
        Some(k) => import_kitty(&k, kitty.as_ref().and_then(|p| p.parent())),
        None => HEADER.to_string(),
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, text);
}

/// Sets options in the file and keeps everything else. The settings page uses it.
pub fn set_options(changes: &[(&str, String)]) -> std::io::Result<()> {
    let Some(path) = path() else { return Ok(()) };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| HEADER.to_string());
    let theme_changed = changes.iter().any(|(k, _)| *k == "theme");
    let mut out = String::new();
    let mut done = vec![false; changes.len()];
    for line in text.lines() {
        let key = line.split_whitespace().next().unwrap_or("");
        if let Some(i) = changes.iter().position(|(k, _)| *k == key) {
            if !done[i] {
                out.push_str(&format!("{} {}\n", changes[i].0, changes[i].1));
                done[i] = true;
            }
            continue;
        }
        // A picked theme wins over colors from kitty.conf, so they turn into comments.
        if theme_changed && is_color_key(key) {
            out.push_str("# ");
        }
        out.push_str(line);
        out.push('\n');
    }
    for (i, (k, v)) in changes.iter().enumerate() {
        if !done[i] {
            out.push_str(&format!("{k} {v}\n"));
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, out)
}

pub fn theme_key(c: Choice) -> &'static str {
    match c {
        Choice::System => "system",
        Choice::Fixed(p) => p.key(),
    }
}

pub fn all_themes() -> Vec<Choice> {
    std::iter::once(Choice::System)
        .chain(Palette::ALL.into_iter().map(Choice::Fixed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Key;

    #[test]
    fn reads_kitty_options() {
        let c = Config::parse(
            "font_family GeistMono NF Medium\nfont_size 12\nbackground_opacity 0.9\ncolor1 #eb6f92\nmap kitty_mod+t no_op\nmap ctrl+alt+s launch --location=hsplit\n",
            None,
        );
        assert_eq!(c.font_family, "GeistMono NF Medium");
        assert_eq!(c.font_size, 12.0);
        assert_eq!(c.opacity, 0.9);
        assert_eq!(c.color("color1"), Some([0xeb, 0x6f, 0x92]));
        let t = c
            .keys
            .iter()
            .find(|(k, _)| k.key == Key::T && k.ctrl && k.shift)
            .unwrap();
        assert_eq!(t.1, Action::Nothing);
        assert!(c.keys.iter().any(|(k, a)| k.alt
            && k.key == Key::S
            && *a == Action::Split(Some(crate::actions::SplitDir::Down))));
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }

    #[test]
    fn import_keeps_known_options_only() {
        let out = import_kitty(
            "font_size 13\nconfirm_os_window_close 0\nforeground #e0def4\nsymbol_map U+E0A0 Nerd\n",
            None,
        );
        assert!(out.contains("font_size 13\n"));
        assert!(out.contains("foreground #e0def4\n"));
        assert!(!out.contains("confirm_os_window_close"));
        assert!(!out.contains("symbol_map"));
    }

    #[test]
    fn short_colors() {
        assert_eq!(parse_color("#fff"), Some([255, 255, 255]));
        assert_eq!(parse_color("red"), None);
    }
}
