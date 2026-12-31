//! macOS: everything comes from `pmset` and `ioreg`, and changes go through one `pmset` call as root.
//! Low Power Mode stands for the profiles. The screen-off and sleep timers are `displaysleep` and `sleep`.
//! macOS has no dim or lock timer, no lid setting and no charge limit that a tool can set.
//! The parsers build everywhere, so their tests also run on Linux.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::collections::HashMap;

use super::battery::Battery;
use crate::model::{Idle, Profile, Source, Step};

/// `pmset -g custom`: one map per power source.
#[derive(Debug, Default, PartialEq)]
pub struct Custom {
    pub battery: HashMap<String, String>,
    pub ac: HashMap<String, String>,
}

pub fn parse_custom(text: &str) -> Custom {
    let mut c = Custom::default();
    let mut on_ac = None;
    for line in text.lines() {
        match line.trim() {
            "Battery Power:" => on_ac = Some(false),
            "AC Power:" => on_ac = Some(true),
            l => {
                let mut f = l.split_whitespace();
                let (Some(k), Some(v), Some(src)) = (f.next(), f.next(), on_ac) else { continue };
                let map = if src { &mut c.ac } else { &mut c.battery };
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    c
}

/// Macs with High Power Mode use `powermode` (0 automatic, 1 low, 2 high). Others have `lowpowermode`.
pub fn profile_of(m: &HashMap<String, String>) -> Option<Profile> {
    if let Some(v) = m.get("powermode") {
        return Some(match v.as_str() {
            "1" => Profile::PowerSaver,
            "2" => Profile::Performance,
            _ => Profile::Balanced,
        });
    }
    m.get("lowpowermode").map(|v| if v == "1" { Profile::PowerSaver } else { Profile::Balanced })
}

/// `pmset` counts minutes. Standby counts seconds.
fn minutes(m: &HashMap<String, String>, key: &str) -> u32 {
    m.get(key).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) * 60
}

pub fn idle_of(c: &Custom) -> Idle {
    let mut idle = Idle::default();
    for (src, m) in [(Source::Plugged, &c.ac), (Source::Battery, &c.battery)] {
        idle.set(Step::ScreenOff, src, minutes(m, "displaysleep"));
        idle.set(Step::Suspend, src, minutes(m, "sleep"));
    }
    idle
}

/// `Now drawing from 'AC Power'` and ` -InternalBattery-0 (id=…)<TAB>82%; charging; 1:20 remaining present: true`.
pub fn parse_batt(text: &str) -> (Option<bool>, Option<(String, u8, String)>) {
    let on_ac = text.lines().next().map(|l| l.contains("'AC Power'"));
    let bat = text.lines().find_map(|l| {
        let l = l.trim().strip_prefix('-')?;
        let name = l.split_whitespace().next()?.to_string();
        let (_, rest) = l.split_once('\t').or_else(|| l.split_once(") "))?;
        let mut parts = rest.split(';').map(str::trim);
        let percent = parts.next()?.trim_end_matches('%').parse().ok()?;
        let status = match parts.next().unwrap_or("") {
            "charging" | "finishing charge" => "Charging",
            "discharging" => "Discharging",
            "charged" => "Full",
            _ => "Not charging",
        };
        Some((name, percent, status.to_string()))
    });
    (on_ac, bat)
}

/// `"CycleCount" = 123` lines from `ioreg -rn AppleSmartBattery`.
pub fn parse_ioreg(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.trim().split_once(" = ")?;
            Some((k.trim_matches('"').to_string(), v.trim().trim_matches('"').to_string()))
        })
        .collect()
}

pub fn battery_of(name: String, percent: u8, status: String, io: &HashMap<String, String>) -> Battery {
    let num = |k: &str| io.get(k).and_then(|v| v.parse::<i64>().ok());
    let design = num("DesignCapacity").filter(|d| *d > 0);
    let full = num("AppleRawMaxCapacity").or_else(|| num("NominalChargeCapacity"));
    // Amperage is a signed 64-bit number that ioreg prints as unsigned, so -1000 mA reads 18446744073709550616.
    let signed = |k: &str| io.get(k).and_then(|v| v.parse::<i64>().ok().or_else(|| v.parse::<u64>().ok().map(|u| u as i64)));
    let amps = signed("InstantAmperage").or_else(|| signed("Amperage"));
    let volts = num("Voltage");
    Battery {
        name,
        percent,
        status,
        health: full.zip(design).map(|(f, d)| f as f32 / d as f32),
        capacity: full.zip(design).map(|(f, d)| (f as f32 / 1000.0, d as f32 / 1000.0, "Ah")),
        cycles: num("CycleCount").map(|c| c as u32),
        model: io.get("DeviceName").cloned().unwrap_or_default(),
        power_w: amps.zip(volts).map(|(a, v)| (a as f32 * v as f32 / 1_000_000.0).abs()).filter(|w| *w > 0.0),
        charge_types: None,
        thresholds: None,
        range: None,
    }
}

/// The `pmset` arguments for one source. Timers round up to whole minutes, because pmset counts minutes.
pub fn pmset_args(flag: &str, profile: Option<Profile>, idle: &Idle, src: Source, high_power: bool) -> String {
    let min = |s: u32| s.div_ceil(60);
    let mut out = format!(
        "{flag} displaysleep {} sleep {}",
        min(idle.get(Step::ScreenOff, src)),
        min(idle.get(Step::Suspend, src))
    );
    if let Some(p) = profile {
        out.push_str(&profile_arg(p, high_power));
    }
    out
}

fn profile_arg(p: Profile, high_power: bool) -> String {
    if high_power {
        let v = match p {
            Profile::PowerSaver => 1,
            Profile::Performance => 2,
            Profile::Balanced => 0,
        };
        format!(" powermode {v}")
    } else {
        format!(" lowpowermode {}", u8::from(p == Profile::PowerSaver))
    }
}

#[cfg(target_os = "macos")]
mod live {
    use super::*;
    use crate::model::Config;
    use crate::poller::Snapshot;
    use crate::sys::{logind, tlp};

    fn run(cmd: &str, args: &[&str]) -> String {
        soroi_desktop_mac::run(cmd, args).unwrap_or_default()
    }

    pub fn read() -> Snapshot {
        let custom = parse_custom(&run("pmset", &["-g", "custom"]));
        let (on_ac, bat) = parse_batt(&run("pmset", &["-g", "batt"]));
        let io = parse_ioreg(&run("ioreg", &["-rn", "AppleSmartBattery"]));
        let battery = bat.map(|(name, percent, status)| battery_of(name, percent, status, &io));
        let profile_ac = profile_of(&custom.ac);
        let profile_bat = profile_of(&custom.battery).or(profile_ac);
        let now = match on_ac {
            Some(false) => profile_bat.map(|p| (p, true)),
            _ => profile_ac.map(|p| (p, false)),
        };
        let config = Config { profile_ac, profile_bat, limit: None, cpu_watts: None, zram_tuned: false, idle: idle_of(&custom), lid: Default::default() };
        Snapshot {
            battery,
            on_ac,
            tlp: tlp::State { installed: profile_ac.is_some(), profile_ac, profile_bat, now, overridden: Vec::new() },
            logind: logind::State { lid: None, can_hibernate: false },
            idle_file: true,
            idle_running: true,
            awake: false,
            platform_profile: None,
            cpu: None,
            memory: None,
            config,
            system_theme: None,
        }
    }

    fn high_power() -> bool {
        run("pmset", &["-g", "custom"]).contains("powermode")
    }

    /// One `pmset` run as root. macOS shows its own password dialog.
    pub fn apply(draft: &Config) -> Result<(), String> {
        let hp = high_power();
        let ac = pmset_args("-c", draft.profile_ac, &draft.idle, Source::Plugged, hp);
        let bat = pmset_args("-b", draft.profile_bat, &draft.idle, Source::Battery, hp);
        soroi_desktop_mac::admin_shell(&format!("/usr/bin/pmset {ac} && /usr/bin/pmset {bat}")).map(|_| ())
    }

    /// Sets the profile of the source in use now, so it holds until the power source changes.
    pub fn now(p: Profile, on_ac: bool) -> Result<(), String> {
        let flag = if on_ac { "-c" } else { "-b" };
        soroi_desktop_mac::admin_shell(&format!("/usr/bin/pmset {flag}{}", profile_arg(p, high_power()))).map(|_| ())
    }
}

#[cfg(target_os = "macos")]
pub use live::{apply, now, read};

#[cfg(test)]
mod tests {
    use super::*;

    const CUSTOM: &str = "Battery Power:\n lowpowermode         1\n displaysleep         2\n sleep                1\n\
                          AC Power:\n lowpowermode         0\n displaysleep         10\n sleep                0\n";

    #[test]
    fn reads_pmset_custom() {
        let c = parse_custom(CUSTOM);
        assert_eq!(profile_of(&c.battery), Some(Profile::PowerSaver));
        assert_eq!(profile_of(&c.ac), Some(Profile::Balanced));
        let idle = idle_of(&c);
        assert_eq!(idle.get(Step::ScreenOff, Source::Plugged), 600);
        assert_eq!(idle.get(Step::Suspend, Source::Battery), 60);
        assert_eq!(idle.get(Step::Dim, Source::Battery), 0);
    }

    #[test]
    fn reads_pmset_batt() {
        let text = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t82%; discharging; 4:41 remaining present: true\n";
        let (ac, b) = parse_batt(text);
        assert_eq!(ac, Some(false));
        assert_eq!(b, Some(("InternalBattery-0".into(), 82, "Discharging".into())));
    }

    #[test]
    fn reads_ioreg() {
        let io = parse_ioreg("    \"CycleCount\" = 210\n    \"DesignCapacity\" = 5000\n    \"AppleRawMaxCapacity\" = 4500\n    \"Voltage\" = 12000\n    \"InstantAmperage\" = 18446744073709550616\n");
        let b = battery_of("InternalBattery-0".into(), 50, "Discharging".into(), &io);
        assert_eq!(b.cycles, Some(210));
        assert!((b.health.unwrap() - 0.9).abs() < 1e-6);
        assert!((b.power_w.unwrap() - 12.0).abs() < 0.01);
    }

    #[test]
    fn writes_pmset_args() {
        let mut idle = Idle::default();
        idle.set(Step::ScreenOff, Source::Battery, 30);
        idle.set(Step::Suspend, Source::Battery, 900);
        assert_eq!(pmset_args("-b", Some(Profile::PowerSaver), &idle, Source::Battery, false), "-b displaysleep 1 sleep 15 lowpowermode 1");
        assert_eq!(pmset_args("-c", Some(Profile::Performance), &idle, Source::Plugged, true), "-c displaysleep 0 sleep 0 powermode 2");
    }
}
