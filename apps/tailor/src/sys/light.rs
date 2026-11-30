//! Screen brightness and night light. The laptop panel goes through brightnessctl, which uses logind,
//! so it needs no root. External screens go through ddcutil (DDC/CI). Night light runs hyprsunset.

use std::path::Path;

use super::{Paths, ini, run};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A /sys/class/backlight device.
    Panel(String),
    /// A ddcutil display number.
    Ddc(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub kind: Kind,
    pub label: String,
    pub detail: String,
    /// 1 to 100.
    pub percent: u32,
}

pub fn panels() -> Vec<Screen> {
    let mut v = Vec::new();
    for (name, dir) in super::subdirs(Path::new("/sys/class/backlight")) {
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok().and_then(|s| s.trim().parse::<f64>().ok());
        let (Some(now), Some(max)) = (read("brightness"), read("max_brightness")) else { continue };
        if max <= 0.0 {
            continue;
        }
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        v.push(Screen {
            kind: Kind::Panel(name.clone()),
            label: "Built-in display".into(),
            detail: format!("{name} · {}", kind.trim()),
            percent: ((now / max * 100.0).round() as u32).clamp(1, 100),
        });
    }
    v
}

/// External screens over DDC/CI. Each read takes a moment, so this runs on the worker.
pub fn ddc_screens() -> Vec<Screen> {
    let Ok(out) = run("ddcutil", &["detect", "--terse"]) else { return Vec::new() };
    parse_detect(&out)
        .into_iter()
        .map(|(n, label)| {
            let percent = run("ddcutil", &["-d", &n.to_string(), "getvcp", "10", "--terse"])
                .ok()
                .and_then(|o| parse_vcp(&o))
                .unwrap_or(50);
            Screen { kind: Kind::Ddc(n), label, detail: format!("DDC display {n}"), percent }
        })
        .collect()
}

fn parse_detect(out: &str) -> Vec<(u32, String)> {
    let mut v: Vec<(u32, String)> = Vec::new();
    for line in out.lines() {
        let l = line.trim();
        if let Some(n) = l.strip_prefix("Display ").and_then(|n| n.trim().parse().ok()) {
            v.push((n, format!("Display {n}")));
        } else if let (Some(m), Some(last)) = (l.strip_prefix("Monitor:"), v.last_mut()) {
            let mut parts = m.trim().split(':');
            let model = parts.nth(1).map(str::trim).filter(|s| !s.is_empty());
            if let Some(model) = model {
                last.1 = model.to_string();
            }
        }
    }
    v
}

/// "VCP 10 C 50 100" holds the current and the max value.
fn parse_vcp(out: &str) -> Option<u32> {
    let f: Vec<&str> = out.split_whitespace().collect();
    let cur: f64 = f.get(3)?.parse().ok()?;
    let max: f64 = f.get(4)?.parse().ok()?;
    (max > 0.0).then(|| ((cur / max * 100.0).round() as u32).clamp(0, 100))
}

pub fn set(kind: &Kind, percent: u32) -> Result<(), String> {
    let p = percent.clamp(1, 100);
    match kind {
        Kind::Panel(dev) => run("brightnessctl", &["-q", "-d", dev, "set", &format!("{p}%")]).map(|_| ()),
        Kind::Ddc(n) => run("ddcutil", &["-d", &n.to_string(), "setvcp", "10", &p.to_string()]).map(|_| ()),
    }
}

/// Why external screens do not show, when they do not.
pub fn ddc_hint() -> Option<&'static str> {
    if !super::has("ddcutil") {
        return Some("Install ddcutil to change the brightness of external screens.");
    }
    let any_i2c = std::fs::read_dir("/dev").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("i2c-"))).unwrap_or(false);
    if !any_i2c {
        return Some("Load the i2c-dev module to reach external screens: sudo modprobe i2c-dev");
    }
    None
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

    #[test]
    fn parses_ddcutil() {
        let detect = "Display 1\n   I2C bus:  /dev/i2c-4\n   Monitor:  DEL:DELL U2723QE:ABC\n\nDisplay 2\n   I2C bus:  /dev/i2c-5\n";
        assert_eq!(parse_detect(detect), [(1, "DELL U2723QE".into()), (2, "Display 2".into())]);
        assert_eq!(parse_vcp("VCP 10 C 40 80"), Some(50));
    }
}
