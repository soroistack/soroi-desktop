//! `~/.config/nib/settings`: one `name = value` per line.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use soroi_desktop_theme::{Choice, Palette, detect_system};

use crate::key::{Key, parse_keys};

pub fn config_file() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("nib").join("settings")
}

/// Sessions, undo history and the list of recent files.
pub fn state_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("NIB_STATE_DIR") {
        return d.into();
    }
    dirs::state_dir().or_else(dirs::data_local_dir).unwrap_or_else(std::env::temp_dir).join("nib")
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: Choice,
    /// The height of the letters in points.
    pub font_size: f32,
    pub relative_numbers: bool,
    pub scroll_off: usize,
    pub wrap: bool,
    pub autosave: bool,
    pub format_on_save: bool,
    pub blame: bool,
    pub inlay_hints: bool,
    pub sessions: bool,
    pub tree_width: usize,
    pub crash_reports: bool,
    /// Own keys: what is typed and what it stands for.
    pub maps: Vec<(char, Vec<Key>, Vec<Key>)>,
    /// Language servers and formatters by name. An empty command turns one off.
    pub servers: HashMap<String, String>,
    pub formatters: HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            font_size: 14.0,
            relative_numbers: true,
            scroll_off: 15,
            wrap: true,
            autosave: true,
            format_on_save: true,
            blame: true,
            inlay_hints: false,
            sessions: true,
            tree_width: 34,
            crash_reports: true,
            maps: Vec::new(),
            servers: HashMap::new(),
            formatters: HashMap::new(),
        }
    }
}

pub const SAMPLE: &str = "\
# Nib settings. Remove the first # of a line to use it. Nib reads the file again when you save it.

# system, rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha, catppuccin-latte,
# tokyo-night, gruvbox-dark, nord or dracula
# theme = system

# font_size = 14
# relative_numbers = on
# scroll_off = 15         # lines kept above and below the cursor
# wrap = on
# autosave = on           # saves when you leave insert mode, the file or the window
# format_on_save = on
# blame = on              # who changed the line, after its end
# inlay_hints = off
# sessions = on           # opens the files of last time in this folder
# tree_width = 34
# crash_reports = on      # sends a report to the Soroi team after a crash

# Own keys: map (normal), vmap (visual) or imap (insert)
# map <leader>w = <C-w>w
# imap jk = <Esc>

# Another command for a language server or a formatter. off turns it off.
# server.eslint = off
# formatter.python = ruff format -
";

impl Settings {
    /// Reads the file. The second value holds the lines it could not use.
    pub fn load() -> (Settings, Vec<String>) {
        Settings::parse(&std::fs::read_to_string(config_file()).unwrap_or_default())
    }

    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut s = Settings::default();
        let mut bad = Vec::new();
        for (i, l) in text.lines().enumerate() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if s.line(l).is_none() {
                bad.push(format!("settings line {}: {l}", i + 1));
            }
        }
        (s, bad)
    }

    /// The colours. The desktop decides unless the settings name a theme.
    pub fn palette(&self) -> Palette {
        match self.theme {
            Choice::Fixed(p) => p,
            Choice::System => detect_system().unwrap_or(Palette::RosePine),
        }
    }

    fn line(&mut self, l: &str) -> Option<()> {
        let (k, v) = l.split_once(" = ").or_else(|| l.split_once('='))?;
        let (k, v) = (k.trim(), v.trim());
        for (word, mode) in [("map ", 'n'), ("vmap ", 'v'), ("imap ", 'i')] {
            if let Some(keys) = k.strip_prefix(word) {
                self.maps.push((mode, parse_keys(keys.trim()), parse_keys(v)));
                return Some(());
            }
        }
        if let Some(name) = k.strip_prefix("server.") {
            self.servers.insert(name.into(), if v == "off" { String::new() } else { v.into() });
            return Some(());
        }
        if let Some(name) = k.strip_prefix("formatter.") {
            self.formatters.insert(name.into(), if v == "off" { String::new() } else { v.into() });
            return Some(());
        }
        let v = v.split(" #").next().unwrap_or(v).trim();
        let flag = || match v {
            "on" | "true" | "yes" => Some(true),
            "off" | "false" | "no" => Some(false),
            _ => None,
        };
        match k {
            "theme" => self.theme = Choice::from_key(v)?,
            "font_size" => self.font_size = v.parse::<f32>().ok()?.clamp(8.0, 40.0),
            "relative_numbers" => self.relative_numbers = flag()?,
            "scroll_off" => self.scroll_off = v.parse().ok()?,
            "wrap" => self.wrap = flag()?,
            "autosave" => self.autosave = flag()?,
            "format_on_save" => self.format_on_save = flag()?,
            "blame" => self.blame = flag()?,
            "inlay_hints" => self.inlay_hints = flag()?,
            "sessions" => self.sessions = flag()?,
            "crash_reports" => self.crash_reports = flag()?,
            "tree_width" => self.tree_width = v.parse::<usize>().ok()?.clamp(10, 200),
            _ => return None,
        }
        Some(())
    }
}

/// Puts a value into the file and keeps the rest of it.
pub fn store(name: &str, value: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(config_file()).unwrap_or_else(|_| SAMPLE.into());
    crate::buffer::write_file(&config_file(), with_value(&text, name, value).as_bytes())
}

fn with_value(text: &str, name: &str, value: &str) -> String {
    let new = format!("{name} = {value}");
    let mut lines: Vec<&str> = text.lines().collect();
    let is = |l: &str| l.split_once('=').is_some_and(|(k, _)| k.trim() == name);
    // The line in use, or the sample line of this setting.
    let at =
        lines.iter().position(|l| is(l)).or_else(|| lines.iter().position(|l| is(l.trim_start_matches(['#', ' ']))));
    match at {
        Some(i) => lines[i] = &new,
        None => lines.push(&new),
    }
    lines.join("\n") + "\n"
}

pub fn home(p: &str) -> PathBuf {
    match (p.strip_prefix('~'), dirs::home_dir()) {
        (Some(rest), Some(h)) => h.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(p),
    }
}

/// A path with `~` for the home folder.
pub fn tilde(p: &Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(&h).ok().map(|r| r.to_path_buf())) {
        Some(r) if r.as_os_str().is_empty() => "~".into(),
        Some(r) => format!("~/{}", r.display()),
        None => p.display().to_string(),
    }
}

const DESKTOP_FILE: &str = include_str!("../assets/nib.desktop");

pub fn claim_code_files() {
    if !Path::new("/usr/share/applications/nib.desktop").exists() {
        return;
    }
    let Some(path) = dirs::config_dir().map(|d| d.join("mimeapps.list")) else { return };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return,
    };
    let next = with_code_defaults(&text);
    if next != text {
        let _ = crate::buffer::write_file(&path, next.as_bytes());
    }
}

fn with_code_defaults(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let head = lines.iter().position(|l| l.trim() == "[Default Applications]");
    let (before, after) = lines.split_at(head.map_or(lines.len(), |h| h + 1));
    let chosen: Vec<&str> = after
        .iter()
        .take_while(|l| !l.trim_start().starts_with('['))
        .filter_map(|l| l.split_once('=').map(|(mime, _)| mime.trim()))
        .collect();
    let mimes = DESKTOP_FILE.lines().find_map(|l| l.strip_prefix("MimeType=")).unwrap_or_default();
    let new: Vec<String> = mimes
        .split(';')
        .filter(|m| !m.is_empty() && *m != "text/plain" && !chosen.contains(m))
        .map(|m| format!("{m}=nib.desktop;"))
        .collect();
    if new.is_empty() {
        return text.to_string();
    }
    let mut out: Vec<&str> = before.to_vec();
    if head.is_none() {
        out.push("[Default Applications]");
    }
    out.extend(new.iter().map(String::as_str));
    out.extend(after);
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_code_files_that_have_no_app_yet() {
        let list = "[Default Applications]\ntext/markdown=soroi-docs.desktop;\n\n[Added Associations]\napplication/json=code.desktop;\n";
        let out = with_code_defaults(list);
        assert!(out.starts_with("[Default Applications]\napplication/json=nib.desktop;\n"));
        assert!(
            out.ends_with(
                "text/markdown=soroi-docs.desktop;\n\n[Added Associations]\napplication/json=code.desktop;\n"
            )
        );
        assert!(!out.contains("text/markdown=nib") && !out.contains("text/plain"));
        assert_eq!(with_code_defaults(&out), out);
        assert!(with_code_defaults("").starts_with("[Default Applications]\ntext/markdown=nib.desktop;\n"));
    }

    #[test]
    fn reads_settings_and_names_bad_lines() {
        let (s, bad) = Settings::parse(
            "theme = nord\nscroll_off=3\n# x\nwrap = maybe\nmap <leader>w = :w<CR>\nserver.eslint = off\n",
        );
        assert_eq!((s.theme, s.scroll_off, s.wrap), (Choice::Fixed(Palette::Nord), 3, true));
        assert_eq!(s.maps[0].2.len(), 3);
        assert_eq!(s.servers["eslint"], "");
        assert_eq!(bad, ["settings line 4: wrap = maybe"]);
        let s = with_value(SAMPLE, "theme", "nord");
        assert!(s.contains("\ntheme = nord\n") && !s.contains("theme = system"));
        assert_eq!(with_value(&s, "theme", "dracula").matches("theme = ").count(), 1);
        // Every line of the sample works once it is on.
        let on: Vec<&str> = SAMPLE.lines().filter_map(|l| l.strip_prefix("# ")).filter(|l| l.contains(" = ")).collect();
        assert_eq!(Settings::parse(&on.join("\n")).1, [""; 0]);
    }
}
