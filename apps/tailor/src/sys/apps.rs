//! Default apps. File types go to ~/.config/mimeapps.list, the same file `xdg-mime default` writes.
//! The terminal goes to ~/.config/xdg-terminals.list, which xdg-terminal-exec and GLib read.

use std::path::Path;

use super::{Paths, exec, ini, run};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Browser,
    Mail,
    Files,
    Terminal,
    Text,
    Images,
    Video,
    Music,
    Pdf,
    Sheets,
    Docs,
    Markdown,
    Code,
}

impl Cat {
    pub const ALL: [Cat; 13] = [
        Cat::Browser,
        Cat::Files,
        Cat::Terminal,
        Cat::Text,
        Cat::Code,
        Cat::Markdown,
        Cat::Images,
        Cat::Video,
        Cat::Music,
        Cat::Pdf,
        Cat::Sheets,
        Cat::Docs,
        Cat::Mail,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Cat::Browser => "Web browser",
            Cat::Mail => "Mail",
            Cat::Files => "Files",
            Cat::Terminal => "Terminal",
            Cat::Text => "Text editor",
            Cat::Images => "Images",
            Cat::Video => "Video",
            Cat::Music => "Music",
            Cat::Pdf => "PDF",
            Cat::Sheets => "Spreadsheets",
            Cat::Docs => "Documents",
            Cat::Markdown => "Markdown",
            Cat::Code => "Code",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Cat::Browser => "Links and web pages",
            Cat::Mail => "mailto: links",
            Cat::Files => "Opening folders",
            Cat::Terminal => "Apps that run in a terminal",
            Cat::Text => "Plain text files",
            Cat::Images => "PNG, JPEG, GIF, WebP, SVG",
            Cat::Video => "MP4, MKV, WebM",
            Cat::Music => "MP3, FLAC, Ogg, WAV",
            Cat::Pdf => "PDF documents",
            Cat::Sheets => "XLSX, ODS, CSV, TSV",
            Cat::Docs => "Word files (.docx)",
            Cat::Markdown => "Markdown files (.md)",
            Cat::Code => "JSON, YAML, TOML, XML and source code",
        }
    }

    /// The types this choice sets. The first one is read to show the current app.
    pub fn mimes(self) -> &'static [&'static str] {
        match self {
            Cat::Browser => &["x-scheme-handler/http", "x-scheme-handler/https", "text/html", "application/xhtml+xml"],
            Cat::Mail => &["x-scheme-handler/mailto"],
            Cat::Files => &["inode/directory"],
            Cat::Terminal => &[],
            Cat::Text => &["text/plain"],
            Cat::Images => &["image/png", "image/jpeg", "image/gif", "image/webp", "image/svg+xml", "image/bmp"],
            Cat::Video => &["video/mp4", "video/x-matroska", "video/webm", "video/quicktime"],
            Cat::Music => &["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav", "audio/mp4"],
            Cat::Pdf => &["application/pdf"],
            Cat::Sheets => &[
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "application/vnd.oasis.opendocument.spreadsheet",
                "text/csv",
                "text/tab-separated-values",
                "application/vnd.ms-excel.sheet.macroEnabled.12",
            ],
            Cat::Docs => &["application/vnd.openxmlformats-officedocument.wordprocessingml.document"],
            Cat::Markdown => &["text/markdown"],
            Cat::Code => &[
                "application/json",
                "application/yaml",
                "application/toml",
                "application/xml",
                "application/sql",
                "text/javascript",
                "text/vnd.trolltech.linguist",
                "application/x-tiled-tsx",
                "text/css",
                "text/x-scss",
                "text/x-sass",
                "application/x-php",
                "text/rust",
                "text/x-go",
                "text/x-python",
                "application/x-ruby",
                "text/x-lua",
                "text/x-shellscript",
                "text/x-csrc",
                "text/x-chdr",
                "text/x-c++src",
                "text/x-c++hdr",
                "text/x-csharp",
                "text/x-java",
                "text/x-patch",
                "text/x-makefile",
                "text/x-dockerfile",
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Desktop file id, like "org.gnome.Nautilus.desktop".
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The shell command that starts it.
    pub command: String,
    mimes: Vec<String>,
    terminal: bool,
    hidden: bool,
}

impl App {
    /// `query` is lower case.
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(query) || self.id.to_lowercase().contains(query)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub cat: Cat,
    pub current: Option<String>,
    pub apps: Vec<App>,
}

/// Desktop files in lookup order. A user file hides a system file with the same id.
pub fn desktop_apps() -> Vec<App> {
    let mut v: Vec<App> = Vec::new();
    for base in super::data_dirs() {
        collect(&base.join("applications"), "", &mut v);
    }
    v
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<App>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if p.is_dir() {
            collect(&p, &format!("{prefix}{name}-"), out);
        } else if let Some(stem) = name.strip_suffix(".desktop") {
            let id = format!("{prefix}{stem}.desktop");
            if out.iter().any(|a| a.id == id) {
                continue;
            }
            if let Some(app) = std::fs::read_to_string(&p).ok().and_then(|t| parse(&id, &t)) {
                out.push(app);
            }
        }
    }
}

fn parse(id: &str, text: &str) -> Option<App> {
    let get = |k: &str| ini::get(text, "Desktop Entry", k);
    if get("Type").as_deref() != Some("Application") {
        return None;
    }
    let list = |k: &str| get(k).map(|v| v.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    let yes = |k: &str| get(k).as_deref() == Some("true");
    let cats: Vec<String> = list("Categories");
    let name = get("Name")?;
    let icon = get("Icon").unwrap_or_default();
    let command = exec::command(&get("Exec").unwrap_or_default(), &name, &icon, yes("Terminal"));
    Some(App {
        id: id.into(),
        name,
        icon,
        command,
        mimes: list("MimeType"),
        terminal: cats.iter().any(|c| c == "TerminalEmulator"),
        hidden: yes("NoDisplay") || yes("Hidden"),
    })
}

fn fits(app: &App, cat: Cat) -> bool {
    match cat {
        Cat::Terminal => app.terminal,
        _ => cat.mimes().iter().any(|m| app.mimes.iter().any(|x| x == m)),
    }
}

/// Apps a person can start, by name.
pub fn launchable(all: &[App]) -> Vec<App> {
    let mut v: Vec<App> = all.iter().filter(|a| !a.hidden && !a.command.is_empty()).cloned().collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

pub fn choices(paths: &Paths, all: &[App]) -> Vec<Choice> {
    Cat::ALL
        .into_iter()
        .map(|cat| {
            let current = current(paths, cat);
            let mut apps: Vec<App> =
                all.iter().filter(|a| fits(a, cat) && (!a.hidden || current.as_deref() == Some(&a.id))).cloned().collect();
            apps.sort_by_key(|a| a.name.to_lowercase());
            Choice { cat, current, apps }
        })
        .collect()
}

fn current(paths: &Paths, cat: Cat) -> Option<String> {
    if cat == Cat::Terminal {
        let text = std::fs::read_to_string(paths.conf("xdg-terminals.list")).unwrap_or_default();
        return text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).map(String::from);
    }
    let mime = cat.mimes()[0];
    let text = std::fs::read_to_string(paths.conf("mimeapps.list")).unwrap_or_default();
    let own = ini::get(&text, "Default Applications", mime).and_then(|v| v.split(';').next().map(str::to_string)).filter(|v| !v.is_empty());
    if own.is_some() || !paths.live {
        return own;
    }
    run("xdg-mime", &["query", "default", mime]).ok().filter(|v| !v.is_empty())
}

pub fn set(paths: &Paths, cat: Cat, id: &str) -> Result<(), String> {
    if cat == Cat::Terminal {
        let path = paths.conf("xdg-terminals.list");
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let rest: Vec<&str> = old.lines().filter(|l| l.trim() != id && !l.trim().is_empty()).collect();
        let mut text = format!("{id}\n");
        for l in rest {
            text.push_str(l);
            text.push('\n');
        }
        return ini::write(&path, &text);
    }
    let pairs: Vec<(&str, String)> = cat.mimes().iter().map(|m| (*m, format!("{id};"))).collect();
    ini::update(&paths.conf("mimeapps.list"), "Default Applications", &pairs, "=")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_files_and_sets_defaults() {
        let t = "[Desktop Entry]\nType=Application\nName=Kitty\nIcon=kitty\nCategories=System;TerminalEmulator;\n";
        let kitty = parse("kitty.desktop", t).unwrap();
        assert!(fits(&kitty, Cat::Terminal) && !fits(&kitty, Cat::Text));
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Link\nName=X\n").is_none());
        let sheets = parse("soroi-sheets.desktop", include_str!("../../../soroi-sheets/assets/soroi-sheets.desktop")).unwrap();
        let docs = parse("soroi-docs.desktop", include_str!("../../../soroi-docs/assets/soroi-docs.desktop")).unwrap();
        assert!(fits(&sheets, Cat::Sheets) && !fits(&sheets, Cat::Docs));
        let nib = parse("nib.desktop", include_str!("../../../nib/assets/nib.desktop")).unwrap();
        assert!(fits(&nib, Cat::Text) && fits(&nib, Cat::Markdown) && Cat::Code.mimes().iter().all(|m| nib.mimes.iter().any(|x| x == m)));
        assert!(fits(&docs, Cat::Docs) && fits(&docs, Cat::Markdown) && !fits(&docs, Cat::Sheets));

        let dir = std::env::temp_dir().join(format!("tailor-apps-{}", std::process::id()));
        let paths = Paths { config: dir.clone(), home: dir.clone(), live: false };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mimeapps.list"), "[Added Associations]\na=b;\n\n[Default Applications]\ntext/plain=gedit.desktop;\n").unwrap();
        set(&paths, Cat::Text, "nvim.desktop").unwrap();
        set(&paths, Cat::Terminal, "kitty.desktop").unwrap();
        set(&paths, Cat::Terminal, "foot.desktop").unwrap();
        assert_eq!(current(&paths, Cat::Text).as_deref(), Some("nvim.desktop"));
        assert_eq!(std::fs::read_to_string(dir.join("xdg-terminals.list")).unwrap(), "foot.desktop\nkitty.desktop\n");
        assert!(std::fs::read_to_string(dir.join("mimeapps.list")).unwrap().starts_with("[Added Associations]\na=b;\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
