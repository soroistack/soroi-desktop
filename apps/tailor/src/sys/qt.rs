//! Qt look through qt6ct, qt5ct and Kvantum. Qt apps read these when they start.

use std::path::PathBuf;

use super::gtk::{Swatch, hex};
use super::{Paths, data_dirs, ini, subdirs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Kvantum,
    Fusion,
}

impl Style {
    pub const ALL: [Style; 2] = [Style::Kvantum, Style::Fusion];

    pub fn key(self) -> &'static str {
        match self {
            Style::Kvantum => "kvantum",
            Style::Fusion => "Fusion",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Style::Kvantum => "Kvantum",
            Style::Fusion => "Fusion",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct KvTheme {
    pub name: String,
    pub swatch: Option<Swatch>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Current {
    pub style: Style,
    pub kvantum: String,
    /// QT_QPA_PLATFORMTHEME of this session. Qt reads qt6ct only when it is qt6ct or qt5ct.
    pub platform_theme: Option<String>,
    pub kvantum_installed: bool,
}

const DEFAULT_KV: Swatch = Swatch { bg: [0xef, 0xef, 0xef], fg: [0x20, 0x20, 0x20], accent: [0x3d, 0xae, 0xe9], view: [0xff, 0xff, 0xff] };

fn kv_roots(paths: &Paths) -> Vec<PathBuf> {
    let mut v = vec![paths.conf("Kvantum")];
    v.extend(data_dirs().into_iter().map(|d| d.join("Kvantum")));
    v
}

/// Kvantum themes: every `<name>.kvconfig` in a theme folder. "Default" is built in.
pub fn kvantum_themes(paths: &Paths) -> Vec<KvTheme> {
    let mut v = vec![KvTheme { name: "Default".into(), swatch: Some(DEFAULT_KV) }];
    for root in kv_roots(paths) {
        for (_, dir) in subdirs(&root) {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "kvconfig") {
                    let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let swatch = std::fs::read_to_string(&p).ok().and_then(|t| kv_swatch(&t));
                    v.push(KvTheme { name, swatch });
                }
            }
        }
    }
    super::sort_unique(&mut v, |t| &t.name);
    v
}

fn kv_color(s: &str) -> Option<[u8; 3]> {
    match s.trim() {
        "white" => Some([255; 3]),
        "black" => Some([0; 3]),
        v => hex(v),
    }
}

fn kv_swatch(text: &str) -> Option<Swatch> {
    let get = |k: &str| ini::get(text, "GeneralColors", k).and_then(|v| kv_color(&v));
    let bg = get("window.color")?;
    Some(Swatch {
        bg,
        fg: get("window.text.color").or_else(|| get("text.color"))?,
        accent: get("highlight.color")?,
        view: get("base.color").unwrap_or(bg),
    })
}

pub fn current(paths: &Paths) -> Current {
    let qt6 = std::fs::read_to_string(paths.conf("qt6ct/qt6ct.conf")).unwrap_or_default();
    let env_style = if paths.live { std::env::var("QT_STYLE_OVERRIDE").ok() } else { None };
    let style = ini::get(&qt6, "Appearance", "style").or(env_style).unwrap_or_default();
    let kv = std::fs::read_to_string(paths.conf("Kvantum/kvantum.kvconfig")).unwrap_or_default();
    Current {
        style: if style.eq_ignore_ascii_case("kvantum") { Style::Kvantum } else { Style::Fusion },
        kvantum: ini::get(&kv, "General", "theme").unwrap_or_else(|| "Default".into()),
        platform_theme: std::env::var("QT_QPA_PLATFORMTHEME").ok().filter(|v| !v.is_empty()),
        kvantum_installed: super::has("kvantummanager") || data_dirs().iter().any(|d| d.join("Kvantum").is_dir()),
    }
}

/// Qt font string. Qt 6 has 16 fields and weight 400; Qt 5 has 10 fields and weight 50.
fn qt_font(family: &str, size: f32, qt6: bool) -> String {
    let size = if size.fract() == 0.0 { format!("{size:.0}") } else { format!("{size}") };
    if qt6 {
        format!("\"{family},{size},-1,5,400,0,0,0,0,0,0,0,0,0,0,1\"")
    } else {
        format!("\"{family},{size},-1,5,50,0,0,0,0,0\"")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    Style(Style),
    Kvantum(String),
    Icons(String),
    Font(String, f32),
    Mono(String, f32),
}

pub fn apply(paths: &Paths, s: &Set) -> Result<(), String> {
    if let Set::Kvantum(name) = s {
        return ini::update(&paths.conf("Kvantum/kvantum.kvconfig"), "General", &[("theme", name.clone())], "=");
    }
    for (file, qt6) in [("qt6ct/qt6ct.conf", true), ("qt5ct/qt5ct.conf", false)] {
        let (section, pairs) = match s {
            Set::Style(st) => ("Appearance", vec![("style", st.key().to_string())]),
            Set::Icons(n) => ("Appearance", vec![("icon_theme", n.clone())]),
            Set::Font(f, size) => ("Fonts", vec![("general", qt_font(f, *size, qt6))]),
            Set::Mono(f, size) => ("Fonts", vec![("fixed", qt_font(f, *size, qt6))]),
            Set::Kvantum(_) => unreachable!(),
        };
        ini::update(&paths.conf(file), section, &pairs, "=")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_kvantum_colors() {
        let t = "[GeneralColors]\nwindow.color=#f5f6f7\nbase.color=white\nhighlight.color=#5294e2\ntext.color=#000000c8\n";
        let s = kv_swatch(t).unwrap();
        assert_eq!((s.view, s.fg, s.dark()), ([255; 3], [0; 3], false));
    }

    #[test]
    fn writes_qt6ct_qt5ct_and_kvantum() {
        let dir = std::env::temp_dir().join(format!("tailor-qt-{}", std::process::id()));
        let paths = Paths { config: dir.clone(), home: dir.clone(), live: false };
        apply(&paths, &Set::Style(Style::Kvantum)).unwrap();
        apply(&paths, &Set::Font("Inter".into(), 10.5)).unwrap();
        apply(&paths, &Set::Kvantum("KvArcDark".into())).unwrap();
        let q6 = std::fs::read_to_string(dir.join("qt6ct/qt6ct.conf")).unwrap();
        assert_eq!(q6, "[Appearance]\nstyle=kvantum\n\n[Fonts]\ngeneral=\"Inter,10.5,-1,5,400,0,0,0,0,0,0,0,0,0,0,1\"\n");
        let q5 = std::fs::read_to_string(dir.join("qt5ct/qt5ct.conf")).unwrap();
        assert!(q5.contains("general=\"Inter,10.5,-1,5,50,0,0,0,0,0\""));
        let c = current(&paths);
        assert_eq!((c.style, c.kvantum.as_str()), (Style::Kvantum, "KvArcDark"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
