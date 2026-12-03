use crate::model::{Charge, Link, Model};
use crate::render::Target;
use crate::settings::Module;

/// Bytes per second in short units: `840 B/s`, `1.2 MB/s`.
pub fn rate(bps: f64) -> String {
    let units = ["B/s", "kB/s", "MB/s", "GB/s"];
    let mut v = bps.max(0.0);
    let mut i = 0;
    while v >= 1000.0 && i + 1 < units.len() {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

pub fn duration(min: u32) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Tooltip lines for a hovered target. `#` starts a heading, `~` dims a line.
pub fn tooltip(model: &Model, target: &Target) -> Option<Vec<String>> {
    let lines = match target {
        Target::Tray(key) => {
            let t = model.tray.iter().find(|t| &t.key == key)?;
            if t.title.is_empty() {
                return None;
            }
            vec![t.title.clone()]
        }
        Target::Workspace(_) => return None,
        Target::Module(m) => match m {
            Module::Clock => {
                let now = chrono::Local::now();
                vec![now.format("%A, %-d %B %Y").to_string(), now.format("~Week %V").to_string()]
            }
            Module::Calendar => {
                let a = model.agenda.as_ref()?;
                if a.lines.is_empty() {
                    return None;
                }
                a.lines.clone()
            }
            Module::Network => {
                let n = model.net.as_ref()?;
                let mut v = match &n.link {
                    Link::Wifi { ssid, signal } => vec![format!("#{ssid}"), format!("Signal {signal}%")],
                    Link::Ethernet => vec!["#Wired".into()],
                    Link::NoAddress => vec![format!("#{}", n.device), "No address yet".into()],
                    Link::Disconnected => vec!["#Disconnected".into()],
                };
                if !n.address.is_empty() {
                    v.push(format!("Address {}", n.address));
                }
                if !n.gateway.is_empty() {
                    v.push(format!("Gateway {}", n.gateway));
                }
                if !n.device.is_empty() && !matches!(n.link, Link::Disconnected) {
                    v.push(format!("~{}   ↓ {}   ↑ {}", n.device, rate(n.down), rate(n.up)));
                }
                v
            }
            Module::Battery => {
                let b = model.battery?;
                let state = match b.charge {
                    Charge::Charging => "Charging",
                    Charge::Discharging => "On battery",
                    Charge::Full => "Full",
                    Charge::Plugged => "Plugged in, not charging",
                };
                let mut v = vec![format!("#{:.0}%  {state}", b.percent)];
                match (b.charge, b.minutes) {
                    (Charge::Discharging, Some(m)) => v.push(format!("{} left", duration(m))),
                    (Charge::Charging, Some(m)) => v.push(format!("Full in {}", duration(m))),
                    _ => {}
                }
                v.push("~Click to switch percent and time".into());
                v
            }
            Module::Backlight => vec![format!("Brightness {}%", model.backlight?), "~Scroll to change".into()],
            Module::Notifications => {
                let n = model.notify?;
                let mut v = vec![if n.paused { "#Do not disturb".into() } else { "#Notifications on".into() }];
                if n.waiting > 0 {
                    v.push(format!("{} waiting", n.waiting));
                }
                v.push("~Click to switch".into());
                v
            }
            Module::Volume => {
                let v = model.volume?;
                vec![
                    if v.muted { format!("#Muted ({}%)", v.percent) } else { format!("#Volume {}%", v.percent) },
                    "~Click to mute, scroll to change".into(),
                ]
            }
            Module::Updates => {
                let u = model.updates?;
                if u.repo + u.aur == 0 {
                    vec!["#Up to date".into()]
                } else {
                    let mut lines = vec![format!("#{} updates", u.repo + u.aur), format!("{} from the repositories", u.repo)];
                    if u.aur > 0 {
                        lines.push(format!("{} from the AUR", u.aur));
                    }
                    lines.push("~Right click opens Upkeep".into());
                    lines
                }
            }
            Module::Workspaces | Module::Window | Module::Tray => return None,
        },
    };
    Some(lines)
}

/// A bad format string in the settings falls back to hours and minutes instead of a panic.
pub fn clock_text(fmt: &str) -> String {
    use std::fmt::Write as _;
    let now = chrono::Local::now();
    let mut s = String::new();
    if write!(s, "{}", now.format(fmt)).is_err() {
        s = now.format("%H:%M").to_string();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_use_short_units() {
        assert_eq!(rate(840.0), "840 B/s");
        assert_eq!(rate(1234.0), "1.2 kB/s");
        assert_eq!(rate(12_500_000.0), "12.5 MB/s");
        assert_eq!(rate(250_000.0), "250 kB/s");
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(5), "5 min");
        assert_eq!(duration(120), "2 h");
        assert_eq!(duration(133), "2 h 13 min");
    }
}
