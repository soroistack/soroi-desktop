//! GTK look: theme, icons, light or dark, fonts and cursor. Writes the same places nwg-look does:
//! gsettings, gtk-3.0 and gtk-4.0 settings.ini, xsettingsd and the default cursor's index.theme.

use std::path::{Path, PathBuf};

use super::{Paths, data_dirs, ini, run, subdirs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Default,
    Light,
    Dark,
}

impl Scheme {
    pub const ALL: [Scheme; 3] = [Scheme::Default, Scheme::Light, Scheme::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Scheme::Default => "No preference",
            Scheme::Light => "Light",
            Scheme::Dark => "Dark",
        }
    }

    fn gsettings(self) -> &'static str {
        match self {
            Scheme::Default => "default",
            Scheme::Light => "prefer-light",
            Scheme::Dark => "prefer-dark",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hinting {
    None,
    Slight,
    Medium,
    Full,
}

impl Hinting {
    pub const ALL: [Hinting; 4] = [Hinting::None, Hinting::Slight, Hinting::Medium, Hinting::Full];

    pub fn key(self) -> &'static str {
        match self {
            Hinting::None => "none",
            Hinting::Slight => "slight",
            Hinting::Medium => "medium",
            Hinting::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Hinting::None => "None",
            Hinting::Slight => "Slight",
            Hinting::Medium => "Medium",
            Hinting::Full => "Full",
        }
    }

    fn from_key(s: &str) -> Hinting {
        Hinting::ALL.into_iter().find(|h| s.contains(h.key())).unwrap_or(Hinting::Slight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smoothing {
    None,
    Grayscale,
    Subpixel,
}

impl Smoothing {
    pub const ALL: [Smoothing; 3] = [Smoothing::None, Smoothing::Grayscale, Smoothing::Subpixel];

    pub fn label(self) -> &'static str {
        match self {
            Smoothing::None => "None",
            Smoothing::Grayscale => "Grayscale",
            Smoothing::Subpixel => "Subpixel",
        }
    }

    fn gsettings(self) -> &'static str {
        match self {
            Smoothing::None => "none",
            Smoothing::Grayscale => "grayscale",
            Smoothing::Subpixel => "rgba",
        }
    }
}

/// Four colors that stand for a theme in the picker: window, text, accent and content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub bg: [u8; 3],
    pub fg: [u8; 3],
    pub accent: [u8; 3],
    pub view: [u8; 3],
}

impl Swatch {
    pub fn dark(&self) -> bool {
        let l = |c: [u8; 3]| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
        l(self.bg) < 128.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub swatch: Option<Swatch>,
}

/// What GTK uses now.
#[derive(Clone, Debug, PartialEq)]
pub struct Current {
    pub theme: String,
    pub icons: String,
    pub scheme: Scheme,
    pub font: String,
    pub mono: String,
    pub hinting: Hinting,
    pub smoothing: Smoothing,
    pub cursor: String,
    pub cursor_size: u32,
}

const ADWAITA: Swatch = Swatch { bg: [0xfa, 0xfa, 0xfa], fg: [0x32, 0x32, 0x38], accent: [0x35, 0x84, 0xe4], view: [0xff, 0xff, 0xff] };
const ADWAITA_DARK: Swatch =
    Swatch { bg: [0x22, 0x22, 0x26], fg: [0xff, 0xff, 0xff], accent: [0x35, 0x84, 0xe4], view: [0x1d, 0x1d, 0x20] };

fn theme_roots(paths: &Paths) -> Vec<PathBuf> {
    let mut v = vec![paths.home.join(".themes")];
    v.extend(data_dirs().into_iter().map(|d| d.join("themes")));
    v
}

/// GTK 3 themes on this machine, plus the two built into GTK. Key-binding themes (Emacs) are left out.
pub fn themes(paths: &Paths) -> Vec<Theme> {
    let mut v = vec![
        Theme { name: "Adwaita".into(), swatch: Some(ADWAITA) },
        Theme { name: "Adwaita-dark".into(), swatch: Some(ADWAITA_DARK) },
    ];
    for root in theme_roots(paths) {
        for (name, dir) in subdirs(&root) {
            let g3 = dir.join("gtk-3.0");
            let real = ["gtk.css", "gtk-dark.css", "gtk.gresource"].iter().any(|f| g3.join(f).is_file());
            if real {
                v.push(Theme { swatch: swatch(&dir), name });
            }
        }
    }
    super::sort_unique(&mut v, |t| &t.name);
    v
}

/// Reads theme colors from gtk-4.0 or gtk-3.0 CSS, or the gtk-2.0 color scheme.
pub fn swatch(dir: &Path) -> Option<Swatch> {
    let mut colors: Vec<(String, [u8; 3])> = Vec::new();
    for f in ["gtk-4.0/gtk.css", "gtk-3.0/gtk.css", "gtk-3.0/gtk-main.css"] {
        if let Ok(css) = std::fs::read_to_string(dir.join(f)) {
            colors.extend(css_colors(&css));
        }
    }
    if let Ok(rc) = std::fs::read_to_string(dir.join("gtk-2.0/gtkrc")) {
        colors.extend(rc_colors(&rc));
    }
    let pick = |names: &[&str]| names.iter().find_map(|n| colors.iter().find(|(k, _)| k == n).map(|(_, c)| *c));
    Some(Swatch {
        bg: pick(&["window_bg_color", "theme_bg_color", "bg_color"])?,
        fg: pick(&["window_fg_color", "theme_fg_color", "fg_color"])?,
        accent: pick(&["accent_bg_color", "theme_selected_bg_color", "selected_bg_color"])?,
        view: pick(&["view_bg_color", "theme_base_color", "base_color"])
            .or_else(|| pick(&["window_bg_color", "theme_bg_color", "bg_color"]))?,
    })
}

fn css_colors(css: &str) -> Vec<(String, [u8; 3])> {
    css.split("@define-color")
        .skip(1)
        .filter_map(|rest| {
            let mut it = rest.split_whitespace();
            let name = it.next()?.to_string();
            let value = it.next()?.trim_end_matches(';');
            Some((name, hex(value)?))
        })
        .collect()
}

fn rc_colors(rc: &str) -> Vec<(String, [u8; 3])> {
    rc.split(['"', '\n'])
        .flat_map(|s| s.split("\\n"))
        .filter_map(|pair| {
            let (k, v) = pair.split_once(':')?;
            Some((k.trim().to_string(), hex(v.trim())?))
        })
        .collect()
}

pub fn hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 | 8 => Some([byte(0)?, byte(2)?, byte(4)?]),
        3 => {
            let n = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v * 17);
            Some([n(0)?, n(1)?, n(2)?])
        }
        _ => None,
    }
}

pub fn gsettings_get(key: &str) -> Option<String> {
    let v = run("gsettings", &["get", "org.gnome.desktop.interface", key]).ok()?;
    Some(v.trim_matches('\'').to_string())
}

fn gsettings_set(key: &str, value: &str) -> Result<(), String> {
    run("gsettings", &["set", "org.gnome.desktop.interface", key, value]).map(|_| ())
}

fn settings_files(paths: &Paths) -> [PathBuf; 2] {
    [paths.conf("gtk-3.0/settings.ini"), paths.conf("gtk-4.0/settings.ini")]
}

pub fn current(paths: &Paths) -> Current {
    let ini_text = std::fs::read_to_string(paths.conf("gtk-3.0/settings.ini")).unwrap_or_default();
    let from_ini = |k: &str| ini::get(&ini_text, "Settings", k);
    let get = |gs: &str, ik: &str| {
        let live = if paths.live { gsettings_get(gs).filter(|v| !v.is_empty()) } else { None };
        live.or_else(|| from_ini(ik)).unwrap_or_default()
    };
    let scheme = match get("color-scheme", "").as_str() {
        "prefer-dark" => Scheme::Dark,
        "prefer-light" => Scheme::Light,
        _ if from_ini("gtk-application-prefer-dark-theme").as_deref() == Some("1") => Scheme::Dark,
        _ => Scheme::Default,
    };
    let live_aa = if paths.live { gsettings_get("font-antialiasing") } else { None };
    let smoothing = match live_aa.as_deref() {
        Some("none") => Smoothing::None,
        Some("rgba") => Smoothing::Subpixel,
        Some(_) => Smoothing::Grayscale,
        None if from_ini("gtk-xft-antialias").as_deref() == Some("0") => Smoothing::None,
        None if from_ini("gtk-xft-rgba").is_some_and(|r| r != "none") => Smoothing::Subpixel,
        None => Smoothing::Grayscale,
    };
    let or = |v: String, d: &str| if v.is_empty() { d.to_string() } else { v };
    Current {
        theme: or(get("gtk-theme", "gtk-theme-name"), "Adwaita"),
        icons: or(get("icon-theme", "gtk-icon-theme-name"), "Adwaita"),
        scheme,
        font: or(get("font-name", "gtk-font-name"), "Cantarell 11"),
        mono: or(get("monospace-font-name", ""), "Monospace 11"),
        hinting: Hinting::from_key(&get("font-hinting", "gtk-xft-hintstyle")),
        smoothing,
        cursor: or(get("cursor-theme", "gtk-cursor-theme-name"), "Adwaita"),
        cursor_size: get("cursor-size", "gtk-cursor-theme-size").parse().unwrap_or(24),
    }
}

/// One GTK setting to change.
#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    Theme(String),
    Icons(String),
    Scheme(Scheme),
    Font(String),
    Mono(String),
    Hinting(Hinting),
    Smoothing(Smoothing),
    Cursor(String, u32),
}

/// Keys for settings.ini, gsettings (key, value) and xsettingsd (key, value).
type Plan = (Vec<(&'static str, String)>, Vec<(&'static str, String)>, Vec<(&'static str, String)>);

fn plan(s: &Set) -> Plan {
    let q = |v: &str| format!("\"{v}\"");
    match s {
        Set::Theme(n) => (vec![("gtk-theme-name", n.clone())], vec![("gtk-theme", n.clone())], vec![("Net/ThemeName", q(n))]),
        Set::Icons(n) => {
            (vec![("gtk-icon-theme-name", n.clone())], vec![("icon-theme", n.clone())], vec![("Net/IconThemeName", q(n))])
        }
        Set::Scheme(sc) => {
            let dark = if *sc == Scheme::Dark { "1" } else { "0" };
            (vec![("gtk-application-prefer-dark-theme", dark.into())], vec![("color-scheme", sc.gsettings().into())], vec![])
        }
        Set::Font(f) => (vec![("gtk-font-name", f.clone())], vec![("font-name", f.clone())], vec![("Gtk/FontName", q(f))]),
        Set::Mono(f) => (vec![], vec![("monospace-font-name", f.clone())], vec![("Gtk/MonospaceFontName", q(f))]),
        Set::Hinting(h) => {
            let on = if *h == Hinting::None { "0" } else { "1" };
            let style = format!("hint{}", h.key());
            (
                vec![("gtk-xft-hinting", on.into()), ("gtk-xft-hintstyle", style.clone())],
                vec![("font-hinting", h.key().into())],
                vec![("Xft/Hinting", on.into()), ("Xft/HintStyle", q(&style))],
            )
        }
        Set::Smoothing(sm) => {
            let aa = if *sm == Smoothing::None { "0" } else { "1" };
            let rgba = if *sm == Smoothing::Subpixel { "rgb" } else { "none" };
            (
                vec![("gtk-xft-antialias", aa.into()), ("gtk-xft-rgba", rgba.into())],
                vec![("font-antialiasing", sm.gsettings().into()), ("font-rgba-order", "rgb".into())],
                vec![("Xft/Antialias", aa.into()), ("Xft/RGBA", q(rgba))],
            )
        }
        Set::Cursor(n, size) => (
            vec![("gtk-cursor-theme-name", n.clone()), ("gtk-cursor-theme-size", size.to_string())],
            vec![("cursor-theme", n.clone()), ("cursor-size", size.to_string())],
            vec![("Gtk/CursorThemeName", q(n)), ("Gtk/CursorThemeSize", size.to_string())],
        ),
    }
}

pub fn apply(paths: &Paths, s: &Set) -> Result<(), String> {
    let (ini_keys, gs_keys, xs_keys) = plan(s);
    if !ini_keys.is_empty() {
        for f in settings_files(paths) {
            ini::update(&f, "Settings", &ini_keys, "=")?;
        }
    }
    let xs = paths.conf("xsettingsd/xsettingsd.conf");
    if xs.is_file() && !xs_keys.is_empty() {
        let text = std::fs::read_to_string(&xs).unwrap_or_default();
        ini::write(&xs, &xsettings(&text, &xs_keys))?;
        if paths.live {
            let _ = run("pkill", &["-HUP", "-x", "xsettingsd"]);
        }
    }
    if let Set::Cursor(n, _) = s {
        default_cursor(paths, n)?;
    }
    if paths.live {
        for (k, v) in gs_keys {
            gsettings_set(k, &v)?;
        }
    }
    Ok(())
}

/// xsettingsd lines are `Key value`. Replaces known keys and adds the rest at the end.
fn xsettings(text: &str, keys: &[(&str, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (k, v) in keys {
        let line = format!("{k} {v}");
        match lines.iter().position(|l| l.split_whitespace().next() == Some(*k)) {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }
    lines.join("\n") + "\n"
}

/// X11 and some toolkits read the cursor from the "default" icon theme.
fn default_cursor(paths: &Paths, name: &str) -> Result<(), String> {
    let file = paths.home.join(".icons/default/index.theme");
    let file = if paths.live { file } else { paths.config.join("icons-default/index.theme") };
    let text = format!("# Written by Tailor.\n[Icon Theme]\nName=Default\nComment=Default Cursor Theme\nInherits={name}\n");
    ini::write(&file, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colors_from_css_and_gtkrc() {
        let css = "@define-color window_bg_color #191724;\n@define-color window_fg_color #e0def4;\n@define-color accent_bg_color #c4a7e7;";
        let rc = "gtk-color-scheme =\n\"base_color:#26233a\\nbg_color:#1f1d2e\\nselected_bg_color:#c4a7e7\\n\"";
        let dir = std::env::temp_dir().join(format!("tailor-gtk-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gtk-4.0")).unwrap();
        std::fs::create_dir_all(dir.join("gtk-2.0")).unwrap();
        std::fs::write(dir.join("gtk-4.0/gtk.css"), css).unwrap();
        std::fs::write(dir.join("gtk-2.0/gtkrc"), rc).unwrap();
        let s = swatch(&dir).unwrap();
        assert_eq!(s.bg, [0x19, 0x17, 0x24]);
        assert_eq!(s.view, [0x26, 0x23, 0x3a]);
        assert!(s.dark());
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(hex("#fff"), Some([255, 255, 255]));
    }

    #[test]
    fn writes_settings_ini_and_xsettingsd() {
        let dir = std::env::temp_dir().join(format!("tailor-gtkw-{}", std::process::id()));
        let paths = Paths { config: dir.clone(), home: dir.clone(), live: false };
        std::fs::create_dir_all(dir.join("xsettingsd")).unwrap();
        std::fs::write(dir.join("xsettingsd/xsettingsd.conf"), "Net/ThemeName \"Old\"\nXft/DPI 98304\n").unwrap();
        apply(&paths, &Set::Theme("Nordic".into())).unwrap();
        apply(&paths, &Set::Hinting(Hinting::Full)).unwrap();
        let g4 = std::fs::read_to_string(dir.join("gtk-4.0/settings.ini")).unwrap();
        assert_eq!(g4, "[Settings]\ngtk-theme-name=Nordic\ngtk-xft-hinting=1\ngtk-xft-hintstyle=hintfull\n");
        let xs = std::fs::read_to_string(dir.join("xsettingsd/xsettingsd.conf")).unwrap();
        assert!(xs.starts_with("Net/ThemeName \"Nordic\"\nXft/DPI 98304\nXft/Hinting 1\n"));
        let c = current(&paths);
        assert_eq!((c.theme.as_str(), c.hinting), ("Nordic", Hinting::Full));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
