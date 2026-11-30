//! Battery level for the top bar. Lookout shows it only while the machine runs on battery.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: f32,
    /// Minutes until the battery is empty, when the system reports a discharge rate.
    pub minutes_left: Option<u32>,
}

/// Returns `None` when the machine has no battery or runs on external power.
#[cfg(target_os = "linux")]
pub fn read() -> Option<Battery> {
    read_sysfs(std::path::Path::new("/sys/class/power_supply"))
}

#[cfg(target_os = "macos")]
pub fn read() -> Option<Battery> {
    let out = std::process::Command::new("pmset").args(["-g", "batt"]).output().ok()?;
    parse_pmset(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn read() -> Option<Battery> {
    None
}

#[cfg(any(target_os = "linux", test))]
fn read_sysfs(root: &std::path::Path) -> Option<Battery> {
    use std::fs;

    let mut external = false;
    let mut external_online = false;
    let mut discharging = false;
    let mut caps = Vec::new();
    let (mut now, mut rate) = (0.0, 0.0);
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
                if get("status").as_deref() == Some("Discharging") {
                    discharging = true;
                }
                if let Some(c) = num("capacity") {
                    caps.push(c);
                }
                // Energy is in µWh and power in µW. Charge is in µAh and current in µA.
                if let Some((n, r)) = num("energy_now").zip(num("power_now")).or_else(|| num("charge_now").zip(num("current_now"))) {
                    now += n;
                    rate += r.abs();
                }
            }
            Some(_) => {
                external = true;
                external_online |= num("online") == Some(1.0);
            }
            None => {}
        }
    }
    // A weak charger can be online while the battery still drains, so a discharging battery always counts.
    let on_battery = discharging || (external && !external_online);
    if caps.is_empty() || !on_battery {
        return None;
    }
    let minutes_left = (discharging && now > 0.0 && rate > 0.0).then(|| (now / rate * 60.0).round() as u32);
    Some(Battery { percent: (caps.iter().sum::<f64>() / caps.len() as f64) as f32, minutes_left })
}

/// Reads `pmset -g batt`, for example:
/// `Now drawing from 'Battery Power'` and ` -InternalBattery-0 (id=1) 64%; discharging; 3:12 remaining present: true`.
#[cfg(any(target_os = "macos", test))]
fn parse_pmset(out: &str) -> Option<Battery> {
    let mut lines = out.lines();
    if !lines.next()?.contains("'Battery Power'") {
        return None;
    }
    let line = lines.find(|l| l.contains("InternalBattery"))?;
    let percent = line.split_whitespace().find_map(|w| w.strip_suffix("%;")?.parse::<f32>().ok())?;
    let minutes_left = line.split("; ").filter(|part| part.contains(" remaining")).find_map(|part| {
        let (h, m) = part.split(" remaining").next()?.trim().split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
    });
    Some(Battery { percent, minutes_left })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        for (f, v) in files {
            fs::write(dir.join(f), format!("{v}\n")).unwrap();
        }
    }

    fn root(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lookout-battery-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn laptop(dir: &Path, ac: &str, status: &str) {
        supply(dir, "AC", &[("type", "Mains"), ("online", ac)]);
        supply(dir, "BAT0", &[("type", "Battery"), ("status", status), ("capacity", "64"), ("charge_now", "3200000"), ("current_now", "1000000")]);
        supply(dir, "hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging"), ("capacity", "10")]);
    }

    #[test]
    fn hidden_on_mains_power() {
        let dir = root("mains");
        laptop(&dir, "1", "Charging");
        assert_eq!(read_sysfs(&dir), None);
    }

    #[test]
    fn shown_on_battery_power() {
        let dir = root("battery");
        laptop(&dir, "0", "Discharging");
        assert_eq!(read_sysfs(&dir), Some(Battery { percent: 64.0, minutes_left: Some(192) }));
    }

    #[test]
    fn usb_c_charger_counts_as_external_power() {
        let dir = root("usbc");
        laptop(&dir, "0", "Charging");
        supply(&dir, "ucsi-source-psy-USBC000:001", &[("type", "USB"), ("scope", "System"), ("online", "1")]);
        assert_eq!(read_sysfs(&dir), None);
    }

    #[test]
    fn desktop_without_battery() {
        let dir = root("desktop");
        supply(&dir, "AC", &[("type", "Mains"), ("online", "0")]);
        assert_eq!(read_sysfs(&dir), None);
    }

    #[test]
    fn pmset_on_battery_and_on_ac() {
        let batt = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t64%; discharging; 3:12 remaining present: true\n";
        assert_eq!(parse_pmset(batt), Some(Battery { percent: 64.0, minutes_left: Some(192) }));
        let estimating = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t80%; discharging; (no estimate) present: true\n";
        assert_eq!(parse_pmset(estimating), Some(Battery { percent: 80.0, minutes_left: None }));
        let ac = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        assert_eq!(parse_pmset(ac), None);
    }
}
