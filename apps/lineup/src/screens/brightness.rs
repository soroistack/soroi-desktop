//! Screen brightness. A built-in panel goes through logind, which needs no root. An external
//! screen goes through DDC/CI with ddcutil: the screen changes its own backlight, as with its buttons.

use std::path::{Path, PathBuf};

use super::run::{has, run};

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Panel { device: String, max: u32 },
    Ddc { bus: u32, max: u32 },
    Demo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Ready { control: Control, percent: u32 },
    /// Why Lineup cannot change it, and what fixes that.
    Blocked(String),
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
fn bus(name: &str) -> Option<u32> {
    let dir = connector_dir(name)?;
    let num = |p: &Path| p.file_name()?.to_str()?.strip_prefix("i2c-")?.parse().ok();
    if let Some(n) = std::fs::read_link(dir.join("ddc")).ok().as_deref().and_then(num) {
        return Some(n);
    }
    std::fs::read_dir(&dir).ok()?.flatten().find_map(|e| num(&e.path()))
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
        return State::Blocked("Lineup cannot find this screen's DDC line.".into());
    };
    let dev = format!("/dev/i2c-{bus}");
    if !Path::new(&dev).exists() {
        return State::Blocked("Load the i2c-dev module: sudo modprobe i2c-dev".into());
    }
    if std::fs::OpenOptions::new().read(true).write(true).open(&dev).is_err() {
        return State::Blocked(format!("Lineup cannot open {dev}. Run sudo usermod -aG i2c $USER, then log out and in."));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vcp() {
        assert_eq!(parse_vcp("VCP 10 C 40 80"), Some((40, 80)));
        assert_eq!(parse_vcp("VCP 10 ERR"), None);
    }
}
