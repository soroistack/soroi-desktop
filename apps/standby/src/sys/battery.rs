//! Reads batteries and the charger from /sys/class/power_supply. Needs no root.

use std::fs;
use std::path::Path;

use crate::model::{Limit, LimitRange};

const ROOT: &str = "/sys/class/power_supply";

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    /// The sysfs name, such as BAT0. TLP keys use it.
    pub name: String,
    pub percent: u8,
    pub status: String,
    /// Full charge now against the design charge, 0 to 1.
    pub health: Option<f32>,
    /// Watt-hours or amp-hours now and by design, with the unit.
    pub capacity: Option<(f32, f32, &'static str)>,
    pub cycles: Option<u32>,
    pub model: String,
    /// Watts going in or out, when the battery reports it.
    pub power_w: Option<f32>,
    /// Dell and Tuxedo firmware modes: (all modes, the one in use).
    pub charge_types: Option<(Vec<String>, String)>,
    /// The thresholds in sysfs now, when the battery has them.
    pub thresholds: Option<Limit>,
    pub range: Option<LimitRange>,
}

impl Battery {
    /// The limit that holds now. Dell and Tuxedo use the thresholds only in Custom mode.
    pub fn live_limit(&self) -> Option<Limit> {
        let t = self.thresholds?;
        match &self.charge_types {
            Some((_, mode)) if mode != "Custom" => None,
            Some(_) => Some(t),
            None => (t.stop < 100).then_some(t),
        }
    }
}

fn read(dir: &Path, f: &str) -> Option<String> {
    fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn num(dir: &Path, f: &str) -> Option<f64> {
    read(dir, f)?.parse().ok()
}

/// "Trickle [Fast] Standard" gives all modes and the one in brackets.
pub fn parse_charge_types(s: &str) -> Option<(Vec<String>, String)> {
    let mut all = Vec::new();
    let mut on = None;
    for w in s.split_whitespace() {
        let name = w.trim_matches(['[', ']']).to_string();
        if w.starts_with('[') {
            on = Some(name.clone());
        }
        all.push(name);
    }
    Some((all, on?))
}

pub fn read_battery(dir: &Path) -> Option<Battery> {
    if read(dir, "type")? != "Battery" || read(dir, "scope").as_deref() == Some("Device") {
        return None;
    }
    let name = dir.file_name()?.to_string_lossy().to_string();
    let percent = num(dir, "capacity").unwrap_or(0.0).clamp(0.0, 100.0) as u8;
    // Batteries report energy (µWh) or charge (µAh), never both.
    let capacity = match (num(dir, "energy_full"), num(dir, "energy_full_design")) {
        (Some(f), Some(d)) => Some((f, d, "Wh")),
        _ => match (num(dir, "charge_full"), num(dir, "charge_full_design")) {
            (Some(f), Some(d)) => Some((f, d, "Ah")),
            _ => None,
        },
    };
    let health = capacity.filter(|(_, d, _)| *d > 0.0).map(|(f, d, _)| (f / d).min(1.0) as f32);
    let power_w = num(dir, "power_now").map(|p| p / 1e6).or_else(|| Some(num(dir, "current_now")? * num(dir, "voltage_now")? / 1e12));
    let model = [read(dir, "manufacturer"), read(dir, "model_name")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let charge_types = read(dir, "charge_types").and_then(|s| parse_charge_types(&s));
    let stop = num(dir, "charge_control_end_threshold").map(|v| v as u8);
    let start = num(dir, "charge_control_start_threshold").map(|v| v as u8);
    let thresholds = stop.map(|stop| Limit { start: start.unwrap_or(0), stop });
    let dell = Path::new("/sys/module/dell_laptop").exists();
    let range = stop.map(|_| match (dell, start.is_some()) {
        (true, true) => LimitRange::DELL,
        (_, has_start) => LimitRange { has_start, ..LimitRange::GENERIC },
    });
    Some(Battery {
        name,
        percent,
        status: read(dir, "status").unwrap_or_else(|| "Unknown".into()),
        health,
        capacity: capacity.map(|(f, d, u)| ((f / 1e6) as f32, (d / 1e6) as f32, u)),
        cycles: num(dir, "cycle_count").map(|c| c as u32).filter(|&c| c > 0),
        model,
        power_w: power_w.map(|w| w.abs() as f32).filter(|&w| w > 0.05),
        charge_types,
        thresholds,
        range,
    })
}

/// The first system battery, and whether mains power is on (None when there is no charger to read).
pub fn scan() -> (Option<Battery>, Option<bool>) {
    let Ok(entries) = fs::read_dir(ROOT) else { return (None, None) };
    let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    let battery = dirs.iter().find_map(|d| read_battery(d));
    let mut ac = None;
    for d in &dirs {
        if read(d, "type").as_deref() == Some("Mains") {
            let on = read(d, "online").as_deref() == Some("1");
            ac = Some(ac.unwrap_or(false) || on);
        }
    }
    (battery, ac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_types_mark_the_mode_in_use() {
        let (all, on) = parse_charge_types("Trickle [Fast] Standard Adaptive Custom").unwrap();
        assert_eq!(all.len(), 5);
        assert_eq!(on, "Fast");
        assert!(parse_charge_types("Standard Custom").is_none());
    }

    #[test]
    fn dell_limit_holds_only_in_custom_mode() {
        let mut b = Battery {
            name: "BAT0".into(),
            percent: 80,
            status: "Charging".into(),
            health: None,
            capacity: None,
            cycles: None,
            model: String::new(),
            power_w: None,
            charge_types: parse_charge_types("Trickle [Fast] Custom"),
            thresholds: Some(Limit { start: 50, stop: 90 }),
            range: Some(LimitRange::DELL),
        };
        assert_eq!(b.live_limit(), None);
        b.charge_types = parse_charge_types("Trickle Fast [Custom]");
        assert_eq!(b.live_limit(), Some(Limit { start: 50, stop: 90 }));
        b.charge_types = None;
        b.thresholds = Some(Limit { start: 0, stop: 100 });
        assert_eq!(b.live_limit(), None);
    }
}
