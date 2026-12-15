//! Screen brightness. A built-in panel goes through the desktop on GNOME and KDE, else through
//! logind, which needs no root. An external screen goes through DDC/CI with ddcutil: the screen
//! changes its own backlight, as with its buttons.

pub mod edid;

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Panel { device: String, max: u32 },
    Ddc { bus: u32, max: u32 },
    /// A demo screen. Setting it changes nothing.
    Demo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Ready { control: Control, percent: u32 },
    /// Why the app cannot change it, and what fixes that.
    Blocked(String),
}

/// A screen plugged into a port, with the port name (eDP-1, DP-1) and the model from its EDID.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub connector: String,
    pub internal: bool,
    pub model: String,
}

/// The connected screens, read from /sys/class/drm. Fast: it asks no screen over DDC/CI.
pub fn connected() -> Vec<Screen> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut v: Vec<Screen> = dir
        .flatten()
        .filter(|e| std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "connected"))
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().to_string();
            let (card, name) = file.split_once('-')?;
            card.starts_with("card").then(|| Screen {
                internal: is_internal(name),
                model: std::fs::read(e.path().join("edid")).ok().and_then(|b| edid::parse(&b)).map(|e| e.model).unwrap_or_default(),
                connector: name.to_string(),
            })
        })
        .collect();
    v.sort_by(|a, b| (!a.internal, &a.connector).cmp(&(!b.internal, &b.connector)));
    v
}

fn is_internal(connector: &str) -> bool {
    ["eDP", "LVDS", "DSI"].iter().any(|p| connector.starts_with(p))
}

fn connector_dir(name: &str) -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/drm").ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name()
            .and_then(|f| f.to_str())
            .and_then(|f| f.split_once('-'))
            .is_some_and(|(card, n)| card.starts_with("card") && n == name)
    })
}

/// The I2C bus of a connector: the `ddc` link, or the DP AUX bus inside the connector folder.
/// Docks and hubs often have neither, so ddcutil's own detection comes last.
fn bus(name: &str) -> Option<u32> {
    let from_sysfs = || {
        let dir = connector_dir(name)?;
        let num = |p: &Path| p.file_name()?.to_str()?.strip_prefix("i2c-")?.parse().ok();
        if let Some(n) = std::fs::read_link(dir.join("ddc")).ok().as_deref().and_then(num) {
            return Some(n);
        }
        std::fs::read_dir(&dir).ok()?.flatten().find_map(|e| num(&e.path()))
    };
    from_sysfs().or_else(|| run("ddcutil", &["detect", "--terse"]).ok().and_then(|out| detect_bus(&out, name)))
}

/// The bus of the display whose "DRM connector" line names this port, in `ddcutil detect --terse`.
fn detect_bus(out: &str, name: &str) -> Option<u32> {
    let mut bus = None;
    for line in out.lines().map(str::trim) {
        if line.starts_with("Display ") || line.starts_with("Invalid display") {
            bus = None;
        } else if let Some(b) = line.strip_prefix("I2C bus:") {
            bus = b.trim().strip_prefix("/dev/i2c-").and_then(|n| n.parse().ok());
        } else if let Some(c) = line.strip_prefix("DRM connector:")
            && c.trim().split_once('-').is_some_and(|(card, n)| card.starts_with("card") && n == name)
        {
            return bus;
        }
    }
    None
}

/// Runs a tool with fixed arguments, never through a shell.
fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("{cmd} is not installed.") } else { format!("cannot run {cmd}: {e}") }
    })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("{cmd} failed") } else { err });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn has(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

fn panel() -> Option<(String, u32, u32)> {
    for e in std::fs::read_dir("/sys/class/backlight").ok()?.flatten() {
        let read = |f: &str| std::fs::read_to_string(e.path().join(f)).ok().and_then(|s| s.trim().parse::<u32>().ok());
        if let (Some(now), Some(max)) = (read("brightness"), read("max_brightness"))
            && max > 0
        {
            return Some((e.file_name().to_string_lossy().to_string(), now, max));
        }
    }
    None
}

/// "VCP 10 C 50 100" holds the current and the max value.
pub fn parse_vcp(out: &str) -> Option<(u32, u32)> {
    let f: Vec<&str> = out.split_whitespace().collect();
    let cur: u32 = f.get(3)?.parse().ok()?;
    let max: u32 = f.get(4)?.parse().ok()?;
    (max > 0).then_some((cur.min(max), max))
}

pub fn read(connector: &str, internal: bool) -> State {
    if internal {
        return match panel() {
            Some((device, now, max)) => State::Ready { percent: (now * 100 + max / 2) / max, control: Control::Panel { device, max } },
            None => State::Blocked("This screen has no backlight control.".into()),
        };
    }
    if !has("ddcutil") {
        return State::Blocked(
            "Install ddcutil to change this screen's brightness (Debian and Ubuntu: sudo apt install ddcutil), then log out and in."
                .into(),
        );
    }
    let Some(bus) = bus(connector) else {
        return State::Blocked("Cannot find this screen's DDC line. Turn on DDC/CI in the screen's own menu.".into());
    };
    let dev = format!("/dev/i2c-{bus}");
    if !Path::new(&dev).exists() {
        return State::Blocked("Load the i2c-dev module: sudo modprobe i2c-dev".into());
    }
    if std::fs::OpenOptions::new().read(true).write(true).open(&dev).is_err() {
        return State::Blocked(format!("Cannot open {dev}. Run sudo usermod -aG i2c $USER, then log out and in."));
    }
    match run("ddcutil", &["--bus", &bus.to_string(), "getvcp", "10", "--terse"]).ok().as_deref().and_then(parse_vcp) {
        Some((cur, max)) => State::Ready { control: Control::Ddc { bus, max }, percent: (cur * 100 + max / 2) / max },
        None => State::Blocked("This screen does not answer. Turn on DDC/CI in the screen's own menu.".into()),
    }
}

pub fn set(control: &Control, percent: u32) -> Result<(), String> {
    let p = percent.min(100);
    match control {
        Control::Panel { device, max } => {
            // GNOME and KDE keep their own brightness value and put it back over a value written
            // past them, a few seconds later. So their own API goes first.
            let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_uppercase();
            let desktop = if desk.contains("KDE") {
                kde_set(p)
            } else if desk.split(':').any(|d| matches!(d, "GNOME" | "UNITY" | "PANTHEON" | "GNOME-CLASSIC" | "GNOME-FLASHBACK")) {
                gnome_set(p)
            } else {
                Err(String::new())
            };
            if desktop.is_ok() {
                return Ok(());
            }
            // At least 1, so the panel never goes black.
            let value = ((p as u64 * *max as u64 / 100) as u32).max(1).to_string();
            let path = Path::new("/sys/class/backlight").join(device).join("brightness");
            if std::fs::write(&path, &value).is_ok() {
                return Ok(());
            }
            run(
                "busctl",
                &[
                    "call",
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1/session/auto",
                    "org.freedesktop.login1.Session",
                    "SetBrightness",
                    "ssu",
                    "backlight",
                    device,
                    &value,
                ],
            )
            .map(|_| ())
        }
        Control::Ddc { bus, max } => {
            let value = (p * max + 50) / 100;
            run("ddcutil", &["--bus", &bus.to_string(), "--noverify", "setvcp", "10", &value.to_string()]).map(|_| ())
        }
        Control::Demo => Ok(()),
    }
}

/// GNOME 48 and older: the settings daemon's Screen interface. GNOME 49 has no public one.
fn gnome_set(percent: u32) -> Result<(), String> {
    run(
        "busctl",
        &[
            "--user",
            "set-property",
            "org.gnome.SettingsDaemon.Power",
            "/org/gnome/SettingsDaemon/Power",
            "org.gnome.SettingsDaemon.Power.Screen",
            "Brightness",
            "i",
            &percent.to_string(),
        ],
    )
    .map(|_| ())
}

/// Plasma 6.2 and newer: PowerDevil's ScreenBrightness, on the display that says it is internal.
fn kde_set(percent: u32) -> Result<(), String> {
    const ROOT: &str = "/org/kde/ScreenBrightness";
    let get = |path: &str, iface: &str, prop: &str| run("busctl", &["--user", "get-property", "org.kde.ScreenBrightness", path, iface, prop]);
    let names = get(ROOT, "org.kde.ScreenBrightness", "DisplaysDBusNames")?;
    for name in quoted(&names) {
        let path = format!("{ROOT}/{name}");
        let display = "org.kde.ScreenBrightness.Display";
        if get(&path, display, "IsInternal")? != "b true" {
            continue;
        }
        let max: u32 = get(&path, display, "MaxBrightness")?.trim_start_matches("i ").parse().map_err(|_| "bad MaxBrightness".to_string())?;
        let value = (percent * max / 100).max(1).to_string();
        // Flag 1 hides Plasma's on-screen indicator.
        return run("busctl", &["--user", "call", "org.kde.ScreenBrightness", &path, display, "SetBrightness", "iu", &value, "1"]).map(|_| ());
    }
    Err("no internal display".into())
}

/// The strings in busctl output such as `as 2 "display0" "display1"`.
fn quoted(out: &str) -> Vec<&str> {
    out.split('"').skip(1).step_by(2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vcp() {
        assert_eq!(parse_vcp("VCP 10 C 40 80"), Some((40, 80)));
        assert_eq!(parse_vcp("VCP 10 ERR"), None);
    }

    #[test]
    fn finds_bus_in_ddcutil_detect() {
        let out = "Display 1\n   I2C bus:          /dev/i2c-4\n   DRM connector:    card1-DP-5\n   drm_connector_id: 101\n   Monitor:          DEL:DELL U2415:ABC\n\nDisplay 2\n   I2C bus:          /dev/i2c-7\n   DRM connector:    card1-DP-6\n";
        assert_eq!(detect_bus(out, "DP-6"), Some(7));
        assert_eq!(detect_bus(out, "DP-5"), Some(4));
        assert_eq!(detect_bus(out, "HDMI-A-1"), None);
    }

    #[test]
    fn reads_busctl_strings() {
        assert_eq!(quoted(r#"as 2 "display0" "display1""#), ["display0", "display1"]);
        assert!(quoted("as 0").is_empty());
    }
}
