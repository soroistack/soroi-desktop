//! Battery and backlight from sysfs. Reads are cheap, so the bar's clock tick does them.

use std::fs;
use std::path::Path;

use crate::model::{Battery, Charge};

pub fn battery() -> Option<Battery> {
    battery_in(Path::new("/sys/class/power_supply"))
}

fn battery_in(root: &Path) -> Option<Battery> {
    let mut caps = Vec::new();
    let (mut now, mut full, mut rate) = (0.0, 0.0, 0.0);
    let mut statuses = Vec::new();
    let mut online = false;
    for entry in fs::read_dir(root).ok()?.flatten() {
        let dir = entry.path();
        let get = |f: &str| fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string());
        let num = |f: &str| get(f).and_then(|s| s.parse::<f64>().ok());
        // Mice, keyboards and headsets report their own batteries with the Device scope.
        if get("scope").as_deref() == Some("Device") {
            continue;
        }
        match get("type").as_deref() {
            Some("Battery") => {
                if num("present") == Some(0.0) {
                    continue;
                }
                statuses.push(get("status").unwrap_or_default());
                if let Some(c) = num("capacity") {
                    caps.push(c);
                }
                // Energy is in µWh and power in µW. Charge is in µAh and current in µA.
                let pair = num("energy_now")
                    .zip(num("energy_full"))
                    .zip(num("power_now"))
                    .or_else(|| num("charge_now").zip(num("charge_full")).zip(num("current_now")));
                if let Some(((n, f), r)) = pair {
                    now += n;
                    full += f;
                    rate += r.abs();
                }
            }
            Some("Mains" | "USB") => online |= num("online") == Some(1.0),
            _ => {}
        }
    }
    if caps.is_empty() {
        return None;
    }
    let has = |s: &str| statuses.iter().any(|x| x == s);
    let charge = if has("Discharging") {
        Charge::Discharging
    } else if has("Charging") {
        Charge::Charging
    } else if has("Full") {
        Charge::Full
    } else if online {
        Charge::Plugged
    } else {
        Charge::Discharging
    };
    let minutes = match charge {
        _ if rate <= 0.0 => None,
        Charge::Discharging if now > 0.0 => Some((now / rate * 60.0).round() as u32),
        Charge::Charging if full > now => Some(((full - now) / rate * 60.0).round() as u32),
        _ => None,
    };
    Some(Battery { percent: (caps.iter().sum::<f64>() / caps.len() as f64) as f32, charge, minutes })
}

/// The first backlight's brightness in percent.
pub fn backlight() -> Option<u32> {
    let dir = fs::read_dir("/sys/class/backlight").ok()?.flatten().next()?.path();
    let num = |f: &str| fs::read_to_string(dir.join(f)).ok()?.trim().parse::<f64>().ok();
    let max = num("max_brightness").filter(|m| *m > 0.0)?;
    Some((num("brightness")? / max * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, files: &[(&str, &str)]) {
        fs::create_dir_all(dir).unwrap();
        for (f, v) in files {
            fs::write(dir.join(f), v).unwrap();
        }
    }

    #[test]
    fn reads_discharging_battery_and_time_left() {
        let root = std::env::temp_dir().join(format!("skyline-bat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write(
            &root.join("BAT0"),
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("capacity", "50"),
                ("energy_now", "20000000"),
                ("energy_full", "40000000"),
                ("power_now", "10000000"),
            ],
        );
        write(&root.join("AC"), &[("type", "Mains"), ("online", "0")]);
        write(&root.join("hidpp_battery_0"), &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")]);
        let b = battery_in(&root).unwrap();
        assert_eq!(b.percent, 50.0);
        assert_eq!(b.charge, Charge::Discharging);
        assert_eq!(b.minutes, Some(120));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn plugged_battery_held_at_a_limit() {
        let root = std::env::temp_dir().join(format!("skyline-bat2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write(&root.join("BAT0"), &[("type", "Battery"), ("status", "Not charging"), ("capacity", "80")]);
        write(&root.join("AC"), &[("type", "Mains"), ("online", "1")]);
        let b = battery_in(&root).unwrap();
        assert_eq!(b.charge, Charge::Plugged);
        assert_eq!(b.minutes, None);
        fs::remove_dir_all(&root).unwrap();
    }
}
