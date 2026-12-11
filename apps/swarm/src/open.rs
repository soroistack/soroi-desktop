//! Opens streams in the player and folders in the file manager.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::fmt;
use crate::settings::Player;

fn spawn(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn system(target: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    spawn(Command::new(opener).arg(target))
}

/// An installed app that opens videos.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoApp {
    /// The desktop file name, like mpv.desktop.
    pub id: String,
    pub name: String,
    exec: String,
}

fn app_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&shared));
    dirs.into_iter().map(|d| d.join("applications")).collect()
}

/// Reads the [Desktop Entry] group. Returns None for entries that are hidden or not apps.
fn read_entry(id: &str, text: &str) -> Option<(VideoApp, String)> {
    let (mut name, mut exec, mut mime, mut cats) = (None, None, String::new(), String::new());
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = line.split_once('=').filter(|_| in_entry) else { continue };
        match k.trim() {
            "Type" if v.trim() != "Application" => return None,
            "NoDisplay" | "Hidden" if v.trim() == "true" => return None,
            "Name" => name = Some(v.trim().to_string()),
            "Exec" => exec = Some(v.trim().to_string()),
            "MimeType" => mime = v.to_string(),
            "Categories" => cats = v.to_string(),
            _ => {}
        }
    }
    let app = VideoApp { id: id.to_string(), name: name?, exec: exec? };
    Some((app, format!("{mime}\n{cats}")))
}

fn entry(id: &str) -> Option<VideoApp> {
    app_dirs().iter().find_map(|d| read_entry(id, &std::fs::read_to_string(d.join(id)).ok()?)).map(|(a, _)| a)
}

/// Apps that say they open videos. Web browsers are left out: they also list video types.
pub fn video_apps() -> Vec<VideoApp> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut apps = Vec::new();
    for dir in app_dirs() {
        let Ok(files) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<_> = files.flatten().map(|f| f.path()).collect();
        files.sort();
        for path in files {
            let Some(id) = path.file_name().and_then(|n| n.to_str()).filter(|n| n.ends_with(".desktop")) else {
                continue;
            };
            // A file in an earlier folder hides the same name in later ones.
            if !seen.insert(id.to_string()) {
                continue;
            }
            let Some((app, info)) = std::fs::read_to_string(&path).ok().and_then(|t| read_entry(id, &t)) else {
                continue;
            };
            if info.contains("video/") && !info.contains("WebBrowser") && id != "swarm.desktop" {
                apps.push(app);
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Splits an Exec line into words. Handles double quotes and backslash escapes.
fn words(exec: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' => cur.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The command line for an Exec value: %u, %U, %f and %F become the link, other field codes go.
fn command_line(exec: &str, url: &str) -> Vec<String> {
    let mut placed = false;
    let mut out = Vec::new();
    for w in words(exec) {
        match w.as_str() {
            "%u" | "%U" | "%f" | "%F" => {
                out.push(url.to_string());
                placed = true;
            }
            "%i" | "%c" | "%k" => {}
            _ => out.push(w.replace("%%", "%")),
        }
    }
    if !placed {
        out.push(url.to_string());
    }
    out
}

fn run(line: Vec<String>) -> Result<(), String> {
    let (bin, args) = line.split_first().ok_or("the player command is empty")?;
    spawn(Command::new(bin).args(args))
}

/// The default app for the stream's file type, from xdg-mime.
fn default_app(url: &str) -> Option<VideoApp> {
    let name = fmt::decode(url.rsplit('/').next()?);
    let out = Command::new("xdg-mime").args(["query", "default", fmt::mime(&name)]).output().ok()?;
    let id = String::from_utf8(out.stdout).ok()?.trim().to_string();
    entry(id.split(';').next()?)
}

/// Plays a stream link. Returns the name of the player that got it.
pub fn play(url: &str, player: &Player) -> Result<String, String> {
    match player {
        Player::App(id) => {
            let app = entry(id).ok_or_else(|| format!("{id} is not installed"))?;
            run(command_line(&app.exec, url)).map(|_| app.name)
        }
        Player::Command(cmd) => run(command_line(cmd, url)).map(|_| words(cmd).first().cloned().unwrap_or_default()),
        // xdg-open would give an http link to the browser, so Swarm asks for the video app itself.
        Player::System => match default_app(url).filter(|_| !cfg!(target_os = "macos")) {
            Some(app) => run(command_line(&app.exec, url)).map(|_| app.name),
            None => system(url).map(|_| "the default app".into()),
        },
    }
}

pub fn folder(path: &Path) -> Result<(), String> {
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    system(&dir.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_command_lines() {
        let url = "http://127.0.0.1:47613/t/h/0/a.mkv";
        assert_eq!(command_line("mpv --player-operation-mode=pseudo-gui -- %U", url).last().unwrap(), url);
        assert_eq!(command_line("/usr/bin/vlc --started-from-file %U", url).len(), 3);
        assert_eq!(command_line("mpv --force-window", url), ["mpv", "--force-window", url]);
        assert_eq!(command_line(r#"env "A B" x %i %f"#, url), ["env", "A B", "x", url]);
        let entry = "[Desktop Entry]\nType=Application\nName=mpv Media Player\nExec=mpv %U\nMimeType=video/mp4;\n[Desktop Action new]\nName=New";
        let (app, info) = read_entry("mpv.desktop", entry).unwrap();
        assert_eq!(app.name, "mpv Media Player");
        assert!(info.contains("video/"));
        assert!(read_entry("x.desktop", "[Desktop Entry]\nName=x\nExec=x\nNoDisplay=true").is_none());
    }
}
