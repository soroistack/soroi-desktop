//! Screen brightness and night light. Brightness comes from soroi-desktop-brightness, shared with
//! Lineup. Night light runs hyprsunset.

pub use soroi_desktop_brightness::{Control, State};
use soroi_desktop_brightness as brightness;

use super::{Paths, ini, run};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub internal: bool,
    pub label: String,
    /// The port, like eDP-1 or DP-1, so two screens of one model can be told apart.
    pub detail: String,
    pub state: State,
}

impl Screen {
    pub fn percent(&self) -> Option<u32> {
        match self.state {
            State::Ready { percent, .. } => Some(percent),
            State::Blocked(_) => None,
        }
    }
}

/// The built-in panel. Fast, so it comes with the first read.
pub fn panels() -> Vec<Screen> {
    screens(true)
}

/// External screens over DDC/CI. Each read takes a moment, so this runs on the worker.
pub fn externals() -> Vec<Screen> {
    screens(false)
}

fn screens(internal: bool) -> Vec<Screen> {
    brightness::connected()
        .into_iter()
        .filter(|s| s.internal == internal)
        .map(|s| Screen {
            internal,
            label: if internal { "Built-in display".into() } else if s.model.is_empty() { s.connector.clone() } else { s.model },
            state: brightness::read(&s.connector, internal),
            detail: s.connector,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Always,
    Schedule,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Off, Mode::Schedule, Mode::Always];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Off => "Off",
            Mode::Always => "Always on",
            Mode::Schedule => "On a schedule",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Always => "always",
            Mode::Schedule => "schedule",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Night {
    pub mode: Mode,
    /// Kelvin. 6500 is neutral.
    pub temperature: u32,
    /// Minutes after midnight when it turns on.
    pub from: u32,
    /// Minutes after midnight when it turns off.
    pub to: u32,
}

impl Default for Night {
    fn default() -> Night {
        Night { mode: Mode::Off, temperature: 4500, from: 21 * 60, to: 7 * 60 }
    }
}

pub fn hhmm(min: u32) -> String {
    format!("{:02}:{:02}", min / 60 % 24, min % 60)
}

fn parse_hhmm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
}

const MARK: &str = "# Written by Tailor. Mode: ";

pub fn conf_path(paths: &Paths) -> std::path::PathBuf {
    paths.conf("hypr/hyprsunset.conf")
}

/// Reads Tailor's own hyprsunset.conf. Another file means the user set it up by hand: Off for Tailor.
pub fn read_night(paths: &Paths) -> Night {
    std::fs::read_to_string(conf_path(paths)).ok().and_then(|t| parse_night(&t)).unwrap_or_default()
}

fn parse_night(text: &str) -> Option<Night> {
    let mode = match text.lines().next()?.strip_prefix(MARK)?.trim() {
        "always" => Mode::Always,
        "schedule" => Mode::Schedule,
        _ => Mode::Off,
    };
    let mut n = Night { mode, ..Night::default() };
    // Profiles: the identity one turns it off in the morning, the warm one turns it on.
    for block in text.split("profile {").skip(1) {
        let body = block.split('}').next().unwrap_or_default();
        let get = |k: &str| body.lines().find_map(|l| l.trim().strip_prefix(k)?.trim().strip_prefix('=').map(|v| v.trim().to_string()));
        let time = get("time").and_then(|t| parse_hhmm(&t));
        if get("identity").as_deref() == Some("true") {
            n.to = time.unwrap_or(n.to);
        } else {
            n.from = time.unwrap_or(n.from);
            n.temperature = get("temperature").and_then(|t| t.parse().ok()).unwrap_or(n.temperature);
        }
    }
    Some(n)
}

pub fn render_night(n: &Night) -> String {
    let mut out = format!("{MARK}{}\n# Change night light in Tailor: it rewrites this file.\n", n.mode.key());
    match n.mode {
        Mode::Always => {
            out.push_str(&format!("\nprofile {{\n    time = 00:00\n    temperature = {}\n}}\n", n.temperature));
        }
        Mode::Off | Mode::Schedule => {
            out.push_str(&format!("\nprofile {{\n    time = {}\n    identity = true\n}}\n", hhmm(n.to)));
            out.push_str(&format!("\nprofile {{\n    time = {}\n    temperature = {}\n}}\n", hhmm(n.from), n.temperature));
        }
    }
    out
}

/// Writes the config. A hand-made config is kept as hyprsunset.conf.before-tailor first.
pub fn save_night(paths: &Paths, n: &Night) -> Result<(), String> {
    let path = conf_path(paths);
    if let Ok(old) = std::fs::read_to_string(&path)
        && !old.starts_with(MARK)
    {
        let backup = path.with_extension("conf.before-tailor");
        if !backup.exists() {
            std::fs::write(&backup, old).map_err(|e| format!("{}: {e}", backup.display()))?;
        }
    }
    ini::write(&path, &render_night(n))
}

pub fn sunset_installed() -> bool {
    super::has("hyprsunset")
}

pub fn sunset_running() -> bool {
    run("pgrep", &["-x", "hyprsunset"]).is_ok()
}

/// Restarts hyprsunset so it reads the new profiles, or stops it when night light is off.
pub fn restart_sunset(p: super::hypr::Provider, n: &Night) -> Result<(), String> {
    if sunset_running() {
        let _ = run("pkill", &["-x", "hyprsunset"]);
        for _ in 0..20 {
            if !sunset_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    if n.mode == Mode::Off {
        return Ok(());
    }
    super::hypr::spawn(p, "hyprsunset")
}

/// Shows a temperature at once while the slider moves. Only works while hyprsunset runs.
pub fn preview(kelvin: u32) {
    let _ = run("hyprctl", &["hyprsunset", "temperature", &kelvin.to_string()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_light_round_trips() {
        for n in [
            Night { mode: Mode::Schedule, temperature: 4000, from: 20 * 60 + 30, to: 6 * 60 },
            Night { mode: Mode::Always, temperature: 3500, ..Night::default() },
        ] {
            let back = parse_night(&render_night(&n)).unwrap();
            assert_eq!((back.mode, back.temperature), (n.mode, n.temperature));
            if n.mode == Mode::Schedule {
                assert_eq!((back.from, back.to), (n.from, n.to));
            }
        }
        assert_eq!(parse_night("max-gamma = 150\n"), None);
    }
}
