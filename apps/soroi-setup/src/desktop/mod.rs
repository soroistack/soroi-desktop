//! The desktop step: detects the desktop and writes its autostart, binds and window rules.
//! Tiling compositors get one Soroi file that their main config includes. GNOME gets gsettings
//! shortcuts. GNOME, KDE and the rest get XDG autostart files. macOS gets LaunchAgents.

mod autostart;
mod gnome;
mod hyprland;
mod macos;
mod niri;
mod sway;

use std::path::{Path, PathBuf};

use soroi_desktop_keys as keys;

use crate::catalog::{App, Rule, Runs, Wire};
use crate::packages;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Hyprland,
    Sway,
    I3,
    Niri,
    Gnome,
    Kde,
    Other,
    MacOs,
}

impl Desktop {
    pub const ALL: [Desktop; 8] = [
        Desktop::Hyprland,
        Desktop::Sway,
        Desktop::I3,
        Desktop::Niri,
        Desktop::Gnome,
        Desktop::Kde,
        Desktop::Other,
        Desktop::MacOs,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Desktop::Hyprland => "hyprland",
            Desktop::Sway => "sway",
            Desktop::I3 => "i3",
            Desktop::Niri => "niri",
            Desktop::Gnome => "gnome",
            Desktop::Kde => "kde",
            Desktop::Other => "other",
            Desktop::MacOs => "macos",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Desktop::Hyprland => "Hyprland",
            Desktop::Sway => "Sway",
            Desktop::I3 => "i3",
            Desktop::Niri => "niri",
            Desktop::Gnome => "GNOME",
            Desktop::Kde => "KDE Plasma",
            Desktop::Other => "Other",
            Desktop::MacOs => "macOS",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Desktop::Hyprland => "writes ~/.config/hypr/soroi.lua",
            Desktop::Sway => "writes ~/.config/sway/soroi.conf",
            Desktop::I3 => "writes ~/.config/i3/soroi.conf",
            Desktop::Niri => "writes ~/.config/niri/soroi.kdl (niri 25.11 or newer)",
            Desktop::Gnome => "keyboard shortcuts in GNOME settings, autostart files",
            Desktop::Kde => "autostart files; you add the shortcuts in System Settings",
            Desktop::Other => "autostart files; you add the shortcuts in your desktop's settings",
            Desktop::MacOs => "LaunchAgents for the background apps; you add the shortcuts in System Settings",
        }
    }

    pub fn from_key(s: &str) -> Option<Desktop> {
        let s = s.trim().to_lowercase();
        if s == "plasma" {
            return Some(Desktop::Kde);
        }
        Desktop::ALL.into_iter().find(|d| d.key() == s || d.label().to_lowercase() == s)
    }
}

/// Facts about this machine that decide which apps fit.
pub struct Env {
    pub arch: bool,
    /// Debian, Ubuntu and their relatives. Setup installs the .deb packages there.
    pub apt: bool,
    pub wayland: bool,
    /// Setup installs with Homebrew there, and every app runs.
    pub mac: bool,
}

impl Env {
    pub fn read() -> Env {
        let wayland = std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
            || std::env::var_os("WAYLAND_DISPLAY").is_some();
        let arch = packages::installed("pacman");
        Env { arch, apt: !arch && packages::apt(), wayland, mac: cfg!(target_os = "macos") }
    }
}

pub fn supports(runs: Runs, d: Desktop, env: &Env) -> bool {
    if d == Desktop::MacOs {
        return runs != Runs::Linux;
    }
    match runs {
        Runs::Anywhere | Runs::Linux => true,
        Runs::Packages => env.arch || env.apt,
        Runs::Wlroots => match d {
            Desktop::Hyprland | Desktop::Sway | Desktop::Niri => true,
            Desktop::Other => env.wayland,
            _ => false,
        },
        Runs::Hyprland => d == Desktop::Hyprland,
    }
}

pub fn needs(runs: Runs) -> &'static str {
    match runs {
        Runs::Anywhere => "",
        Runs::Packages => "needs pacman or apt (Arch, Debian, Ubuntu)",
        Runs::Wlroots => "needs a wlroots compositor like Hyprland, Sway or niri",
        Runs::Hyprland => "needs Hyprland",
        Runs::Linux => "needs Linux",
    }
}

/// The desktop of this session, and how setup found it. Outside a session it looks at config files.
pub fn detect() -> (Desktop, &'static str) {
    if cfg!(target_os = "macos") {
        return (Desktop::MacOs, "this system");
    }
    let var = |k: &str| std::env::var_os(k).is_some();
    if var("HYPRLAND_INSTANCE_SIGNATURE") {
        return (Desktop::Hyprland, "this session");
    }
    if var("NIRI_SOCKET") {
        return (Desktop::Niri, "this session");
    }
    if var("SWAYSOCK") {
        return (Desktop::Sway, "this session");
    }
    if var("I3SOCK") {
        return (Desktop::I3, "this session");
    }
    let current = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    for (name, d) in [
        ("hyprland", Desktop::Hyprland),
        ("niri", Desktop::Niri),
        ("sway", Desktop::Sway),
        ("i3", Desktop::I3),
        ("gnome", Desktop::Gnome),
        ("kde", Desktop::Kde),
    ] {
        if current.split(':').any(|p| p == name) {
            return (d, "XDG_CURRENT_DESKTOP");
        }
    }
    if !current.is_empty() {
        return (Desktop::Other, "XDG_CURRENT_DESKTOP");
    }
    let Some(cfg) = dirs::config_dir() else { return (Desktop::Other, "nothing found") };
    for (file, d) in [
        ("hypr/hyprland.lua", Desktop::Hyprland),
        ("niri/config.kdl", Desktop::Niri),
        ("sway/config", Desktop::Sway),
        ("i3/config", Desktop::I3),
    ] {
        if cfg.join(file).exists() {
            return (d, "config files");
        }
    }
    (Desktop::Other, "nothing found")
}

/// What the user's own config does already. Setup never adds a second bind for a key.
#[derive(Default)]
pub struct Existing {
    /// Bound keys in the `keys::normalize` form.
    pub binds: Vec<String>,
    /// Commands the session starts.
    pub starts: Vec<String>,
    /// Hyprland: rule names. Sway, i3 and niri: app ids in window rules.
    pub rules: Vec<String>,
}

impl Existing {
    fn has_bind(&self, keys: &str) -> bool {
        self.binds.contains(&keys::normalize(keys))
    }

    fn has_start(&self, cmd: &str) -> bool {
        self.starts.iter().any(|s| s.contains(cmd))
    }

    /// The first of `names` that the config starts as a program of its own. A name inside a
    /// longer word or a path to something else, like "ags" in "flags", does not count.
    fn rival(&self, names: &[&'static str]) -> Option<&'static str> {
        let words = |s: &str| -> Vec<String> {
            s.split(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c))).map(str::to_string).collect()
        };
        names.iter().copied().find(|n| self.starts.iter().any(|s| words(s).iter().any(|w| w == n)))
    }
}

pub fn existing(d: Desktop) -> Existing {
    let mut ex = configured(d);
    // A systemd user unit or a script can start a program that the desktop config does not name.
    for app in crate::catalog::APPS {
        for item in app.wire {
            if let Wire::Start { replaces, .. } = item {
                ex.starts.extend(replaces.iter().filter(|r| runs_now(r)).map(|r| r.to_string()));
            }
        }
    }
    ex
}

fn configured(d: Desktop) -> Existing {
    match d {
        Desktop::Hyprland => hyprland::existing(),
        Desktop::Sway | Desktop::I3 => sway::existing(d == Desktop::I3),
        Desktop::Niri => niri::existing(),
        Desktop::Gnome => gnome::existing(),
        Desktop::Kde | Desktop::Other => autostart::existing(),
        Desktop::MacOs => macos::existing(),
    }
}

fn rule_id(d: Desktop, app: &str, rule: Rule) -> String {
    match d {
        Desktop::Hyprland => hyprland::rule_name(app, rule),
        _ => app.to_string(),
    }
}

pub struct Plan {
    pub desktop: Desktop,
    pub keep: Vec<(&'static App, Wire)>,
    pub skip: Vec<(&'static App, Wire, String)>,
}

pub fn plan(apps: &[&'static App], d: Desktop, env: &Env, ex: &Existing) -> Plan {
    let mut p = Plan { desktop: d, keep: Vec::new(), skip: Vec::new() };
    let by_hand = match d {
        Desktop::Kde => Some("add it in System Settings, Keyboard, Shortcuts"),
        Desktop::Other => Some("add it in your desktop's keyboard settings"),
        Desktop::MacOs => Some("add it in System Settings, Keyboard, Keyboard Shortcuts"),
        _ => None,
    };
    for &app in apps {
        for &item in app.wire {
            let rival = match item {
                Wire::Start { replaces, .. } => ex.rival(replaces),
                _ => None,
            };
            let why = match item {
                _ if !supports(app.runs, d, env) => Some(needs(app.runs)),
                Wire::Start { on, .. } | Wire::Bind { on, .. } if !supports(on, d, env) => Some(needs(on)),
                Wire::Start { cmd, .. } if ex.has_start(cmd) => Some("your config starts it already"),
                Wire::Bind { .. } if by_hand.is_some() => by_hand,
                Wire::Bind { keys, .. } if ex.has_bind(keys) => Some("the key is bound already"),
                Wire::Rule { .. } if matches!(d, Desktop::Gnome | Desktop::Kde | Desktop::Other | Desktop::MacOs) => {
                    Some("this desktop takes no window rules from setup")
                }
                Wire::Rule { app, rule } if ex.rules.contains(&rule_id(d, app, rule)) => {
                    Some("a rule for this window exists")
                }
                _ => None,
            };
            match why {
                Some(w) => p.skip.push((app, item, w.to_string())),
                None => match rival {
                    Some(r) => p.skip.push((app, item, format!("{r} does this now. Start {} instead of it", app.name))),
                    None => p.keep.push((app, item)),
                },
            }
        }
    }
    p
}

pub fn describe(item: Wire) -> String {
    match item {
        Wire::Start { cmd, .. } => format!("start {cmd}"),
        Wire::Bind { keys, cmd, .. } => format!("{keys} runs {cmd}"),
        Wire::Rule { app, rule: Rule::Popover } => format!("window rule: {app} floats under the bar"),
        Wire::Rule { app, rule: Rule::Launcher } => format!("window rule: {app} stays on top"),
    }
}

/// What the desktop step writes, as text for a dry run.
pub fn preview(p: &Plan) -> Vec<(String, String)> {
    match p.desktop {
        Desktop::Hyprland => vec![(tilde(&hyprland::file()), hyprland::render(p))],
        Desktop::Sway | Desktop::I3 => {
            let i3 = p.desktop == Desktop::I3;
            vec![(tilde(&sway::file(i3)), sway::render(p, i3))]
        }
        Desktop::Niri => vec![(tilde(&niri::file()), niri::render(p))],
        Desktop::Gnome => {
            let mut v = vec![("GNOME shortcuts".to_string(), gnome::render(p))];
            v.extend(autostart::preview(p));
            v
        }
        Desktop::Kde | Desktop::Other => autostart::preview(p),
        Desktop::MacOs => macos::preview(p),
    }
}

/// Writes the desktop config. Returns what it did, one line each.
pub fn write(p: &Plan) -> Result<Vec<String>, String> {
    match p.desktop {
        Desktop::Hyprland => hyprland::write(p),
        Desktop::Sway | Desktop::I3 => sway::write(p, p.desktop == Desktop::I3),
        Desktop::Niri => niri::write(p),
        Desktop::Gnome => {
            let mut done = gnome::write(p)?;
            done.extend(autostart::write(p)?);
            Ok(done)
        }
        Desktop::Kde | Desktop::Other => autostart::write(p),
        Desktop::MacOs => macos::write(p),
    }
}

pub fn remove(d: Desktop) -> Result<Vec<String>, String> {
    if d == Desktop::MacOs {
        return macos::remove();
    }
    let mut done = match d {
        Desktop::Hyprland => hyprland::remove()?,
        Desktop::Sway | Desktop::I3 => sway::remove(d == Desktop::I3)?,
        Desktop::Niri => niri::remove()?,
        Desktop::Gnome => gnome::remove()?,
        Desktop::Kde | Desktop::Other | Desktop::MacOs => Vec::new(),
    };
    done.extend(autostart::remove()?);
    Ok(done)
}

fn runs_now(program: &str) -> bool {
    let kernel_name = &program[..program.len().min(15)];
    std::process::Command::new("pgrep")
        .args(["-x", "--", kernel_name])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn running(cmd: &str) -> bool {
    std::process::Command::new("pgrep")
        .args(["-f", "--", cmd])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Starts the new autostart commands now, so the user need not log in again. Only inside a
/// running session of the same desktop. Each gets its own process group, so it outlives setup.
pub fn start_now(p: &Plan) -> Vec<String> {
    use std::os::unix::process::CommandExt;
    let in_session = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    if !in_session || detect().0 != p.desktop {
        return Vec::new();
    }
    let mut done = Vec::new();
    for (_, item) in &p.keep {
        let Wire::Start { cmd, .. } = *item else { continue };
        if running(cmd) {
            continue;
        }
        let r = std::process::Command::new("sh")
            .args(["-c", cmd])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn();
        done.push(match r {
            Ok(_) => format!("started {cmd}"),
            Err(e) => format!("cannot start {cmd}: {e}"),
        });
    }
    done
}

pub fn tilde(p: &Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config"))
}

/// True when the command needs a shell: pipes, `||`, quotes and the like.
fn needs_shell(cmd: &str) -> bool {
    cmd.chars().any(|c| !(c.is_ascii_alphanumeric() || " ._/-=:".contains(c)))
}

/// Writes through a symlink to the real file, by a temp file and a rename, so a crash leaves the old file.
fn replace(path: &Path, text: &str) -> Result<(), String> {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = real.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut tmp = real.clone().into_os_string();
    tmp.push(".soroi-setup.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", real.display()))?;
    std::fs::rename(&tmp, &real).map_err(|e| format!("cannot replace {}: {e}", real.display()))
}

/// A main config that includes setup's own file with one line.
struct Included {
    main: PathBuf,
    ours: PathBuf,
    /// The include line, like `require("soroi")`.
    line: String,
    comment: String,
}

impl Included {
    /// `text` with the include line at the end. None when it has one already.
    fn with_line(&self, text: &str) -> Option<String> {
        if text.lines().any(|l| l.trim() == self.line) {
            return None;
        }
        Some(format!("{}\n\n{}\n{}\n", text.trim_end(), self.comment, self.line))
    }

    /// `text` without the include line and its comment. None when it has no include line.
    fn without_line(&self, text: &str) -> Option<String> {
        if !text.lines().any(|l| l.trim() == self.line) {
            return None;
        }
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != self.line && l.trim() != self.comment).collect();
        Some(kept.join("\n").trim_end().to_string() + "\n")
    }

    /// Writes our file and adds the include line. The first change saves the old main config.
    fn write(&self, text: &str) -> Result<Vec<String>, String> {
        let mut done = Vec::new();
        replace(&self.ours, text)?;
        done.push(format!("wrote {}", tilde(&self.ours)));
        let main =
            std::fs::read_to_string(&self.main).map_err(|e| format!("cannot read {}: {e}", tilde(&self.main)))?;
        if let Some(next) = self.with_line(&main) {
            let mut backup = self.main.clone().into_os_string();
            backup.push(".before-soroi-setup");
            let backup = PathBuf::from(backup);
            if !backup.exists() {
                std::fs::write(&backup, &main).map_err(|e| format!("cannot write {}: {e}", tilde(&backup)))?;
                done.push(format!("saved the old config as {}", tilde(&backup)));
            }
            replace(&self.main, &next)?;
            done.push(format!("added {} to {}", self.line, tilde(&self.main)));
        }
        Ok(done)
    }

    fn remove(&self) -> Result<Vec<String>, String> {
        let mut done = Vec::new();
        if let Ok(text) = std::fs::read_to_string(&self.main)
            && let Some(next) = self.without_line(&text)
        {
            replace(&self.main, &next)?;
            done.push(format!("removed {} from {}", self.line, tilde(&self.main)));
        }
        if self.ours.exists() {
            std::fs::remove_file(&self.ours).map_err(|e| format!("cannot delete {}: {e}", tilde(&self.ours)))?;
            done.push(format!("deleted {}", tilde(&self.ours)));
        }
        Ok(done)
    }
}

/// The text of every file in `dir` with extension `ext`, except `skip`. Sorted by name.
fn read_dir_text(dir: &Path, ext: Option<&str>, skip: &str) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else { return String::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    let mut out = String::new();
    for f in files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let ext_ok = match ext {
            Some(e) => f.extension().is_some_and(|x| x == e),
            None => !name.contains('.') || name.ends_with(".conf"),
        };
        if ext_ok && name != skip {
            out.push_str(&std::fs::read_to_string(&f).unwrap_or_default());
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;

    fn apps(names: &[&str]) -> Vec<&'static App> {
        names.iter().map(|n| catalog::find(n).unwrap()).collect()
    }

    fn wayland() -> Env {
        Env { arch: true, apt: false, wayland: true, mac: false }
    }

    #[test]
    fn plan_skips_what_the_config_has() {
        let ex = Existing {
            binds: vec!["SUPER+space".into()],
            starts: vec!["backdrop --daemon".into()],
            rules: vec!["dayglass-popover".into()],
        };
        let p = plan(&apps(&["beacon", "backdrop", "dayglass", "viewfinder"]), Desktop::Hyprland, &wayland(), &ex);
        let skipped: Vec<String> = p.skip.iter().map(|(_, i, _)| describe(*i)).collect();
        assert_eq!(
            skipped,
            ["SUPER + space runs beacon", "start backdrop --daemon", "window rule: dayglass floats under the bar"]
        );
        let kept: Vec<String> = p.keep.iter().map(|(_, i)| describe(*i)).collect();
        assert!(kept.contains(&"start beacon --clipboard-watch".to_string()));
        assert!(kept.contains(&"Print runs viewfinder".to_string()));
    }

    #[test]
    fn a_bar_is_not_started_next_to_another_bar() {
        let bar = apps(&["skyline"]);
        let with = |start: &str| Existing { starts: vec![start.into()], ..Default::default() };
        let p = plan(&bar, Desktop::Niri, &wayland(), &with("spawn-at-startup \"waybar\""));
        assert!(p.keep.is_empty());
        assert_eq!(p.skip[0].2, "waybar does this now. Start skyline instead of it");
        let p = plan(&bar, Desktop::Hyprland, &wayland(), &with("hl.exec_cmd(\"app --flags\")"));
        assert_eq!(describe(p.keep[0].1), "start skyline");
        let p = plan(&bar, Desktop::Sway, &wayland(), &with("exec skyline"));
        assert_eq!(p.skip[0].2, "your config starts it already");
        assert_eq!(plan(&bar, Desktop::Gnome, &wayland(), &Existing::default()).skip[0].2, needs(Runs::Wlroots));
    }

    #[test]
    fn the_password_agent_starts_alone_and_only_on_linux() {
        let latch = apps(&["latch"]);
        let kde = Existing {
            starts: vec!["hl.exec_cmd(\"/usr/lib/polkit-kde-authentication-agent-1\")".into()],
            ..Default::default()
        };
        let starts = |p: &Plan| p.keep.iter().any(|(_, i)| describe(*i) == "start latch-agent");
        assert!(starts(&plan(&latch, Desktop::Hyprland, &wayland(), &Existing::default())));
        assert!(!starts(&plan(&latch, Desktop::Hyprland, &wayland(), &kde)));
        assert!(!starts(&plan(&latch, Desktop::MacOs, &wayland(), &Existing::default())));
    }

    #[test]
    fn gnome_gets_no_wlroots_lines_or_rules() {
        let p = plan(&apps(&["beacon", "dayglass"]), Desktop::Gnome, &wayland(), &Existing::default());
        let kept: Vec<String> = p.keep.iter().map(|(_, i)| describe(*i)).collect();
        assert_eq!(kept, ["SUPER + space runs beacon"]);
        assert!(p.skip.iter().any(|(_, _, w)| w == needs(Runs::Wlroots)));
    }

    #[test]
    fn kde_lists_binds_by_hand() {
        let p = plan(&apps(&["lookout"]), Desktop::Kde, &wayland(), &Existing::default());
        assert!(p.keep.is_empty());
        assert!(p.skip[0].2.contains("System Settings"));
    }

    #[test]
    fn apps_fit_their_desktops() {
        let x11 = Env { arch: false, apt: false, wayland: false, mac: false };
        assert!(supports(Runs::Wlroots, Desktop::Niri, &x11));
        assert!(!supports(Runs::Wlroots, Desktop::I3, &x11));
        assert!(!supports(Runs::Wlroots, Desktop::Other, &x11));
        assert!(supports(Runs::Wlroots, Desktop::Other, &wayland()));
        assert!(!supports(Runs::Packages, Desktop::Hyprland, &x11));
        assert!(supports(Runs::Packages, Desktop::Gnome, &Env { arch: false, apt: true, wayland: true, mac: false }));
        assert_eq!(Desktop::from_key("Plasma"), Some(Desktop::Kde));
        assert_eq!(Desktop::from_key("GNOME"), Some(Desktop::Gnome));
    }

    #[test]
    fn include_line_is_added_and_removed_once() {
        let inc = Included {
            main: PathBuf::new(),
            ours: PathBuf::new(),
            line: "include x".into(),
            comment: "# Soroi".into(),
        };
        let with = inc.with_line("a\nb\n").unwrap();
        assert_eq!(with, "a\nb\n\n# Soroi\ninclude x\n");
        assert_eq!(inc.with_line(&with), None);
        assert_eq!(inc.without_line(&with).unwrap(), "a\nb\n");
    }
}
