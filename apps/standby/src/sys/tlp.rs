//! TLP: power profiles and charge thresholds. Reads need no root; Standby writes one drop-in as root.

use std::fs;
use std::path::Path;

use crate::model::{Limit, Profile};

pub const DROP_IN: &str = "/etc/tlp.d/90-standby.conf";
/// TLP merges all config files into this one on each run. Anyone can read it.
const RUN_CONF: &str = "/run/tlp/run.conf";
const LAST_PWR: &str = "/run/tlp/last_pwr";
/// /etc/tlp.conf wins over every drop-in.
const MAIN_CONF: &str = "/etc/tlp.conf";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub installed: bool,
    pub profile_ac: Option<Profile>,
    pub profile_bat: Option<Profile>,
    /// The profile TLP applied last, and whether it ran on battery.
    pub now: Option<(Profile, bool)>,
    /// Keys Standby writes that /etc/tlp.conf sets too. Those keep their /etc/tlp.conf value.
    pub overridden: Vec<String>,
}

/// KEY="value" lines, comments skipped.
pub fn parse_conf(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.starts_with('#') {
                return None;
            }
            let (k, v) = l.split_once('=')?;
            let v = v.split(" #").next().unwrap_or(v).trim().trim_matches('"');
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

fn get<'a>(conf: &'a [(String, String)], key: &str) -> Option<&'a str> {
    conf.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

pub fn read(battery: Option<&str>) -> State {
    let installed = Path::new("/usr/bin/tlp").exists() || Path::new("/usr/sbin/tlp").exists();
    let conf = parse_conf(&fs::read_to_string(RUN_CONF).unwrap_or_default());
    let main = parse_conf(&fs::read_to_string(MAIN_CONF).unwrap_or_default());
    let mut keys = vec!["TLP_PROFILE_AC".to_string(), "TLP_PROFILE_BAT".to_string()];
    if let Some(b) = battery {
        keys.push(format!("START_CHARGE_THRESH_{b}"));
        keys.push(format!("STOP_CHARGE_THRESH_{b}"));
    }
    let now = fs::read_to_string(LAST_PWR).ok().and_then(|s| {
        let mut it = s.split_whitespace().map(|n| n.parse::<u8>().ok());
        let p = Profile::from_index(it.next()??)?;
        Some((p, it.next()?? == 1))
    });
    State {
        installed,
        // TLP's own defaults when nothing sets them.
        profile_ac: installed.then(|| get(&conf, "TLP_PROFILE_AC").and_then(Profile::from_key).unwrap_or(Profile::Performance)),
        profile_bat: installed.then(|| get(&conf, "TLP_PROFILE_BAT").and_then(Profile::from_key).unwrap_or(Profile::Balanced)),
        now,
        overridden: keys.into_iter().filter(|k| get(&main, k).is_some()).collect(),
    }
}

/// The drop-in Standby owns. TLP reads /etc/tlp.d in name order, so 90 comes after most others.
pub fn render(ac: Profile, bat: Profile, limit: Option<(&str, Limit)>) -> String {
    let mut s = String::from("# Written by Standby. Changes here show in Standby; Standby rewrites this file on Apply.\n");
    s += &format!("TLP_PROFILE_AC={}\nTLP_PROFILE_BAT={}\n", ac.key(), bat.key());
    if let Some((b, l)) = limit {
        s += &format!("START_CHARGE_THRESH_{b}={}\nSTOP_CHARGE_THRESH_{b}={}\n", l.start, l.stop);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf_reads_last_value_and_skips_comments() {
        let c = parse_conf("#TLP_PROFILE_AC=SAV\nTLP_PROFILE_AC=\"BAL\"\nTLP_PROFILE_AC=PRF # note\n");
        assert_eq!(get(&c, "TLP_PROFILE_AC"), Some("PRF"));
    }

    #[test]
    fn drop_in_has_thresholds_only_with_a_limit() {
        let s = render(Profile::Performance, Profile::PowerSaver, None);
        assert!(s.contains("TLP_PROFILE_AC=PRF\nTLP_PROFILE_BAT=SAV\n"));
        assert!(!s.contains("THRESH"));
        let s = render(Profile::Balanced, Profile::Balanced, Some(("BAT0", Limit { start: 70, stop: 80 })));
        assert!(s.contains("START_CHARGE_THRESH_BAT0=70\nSTOP_CHARGE_THRESH_BAT0=80\n"));
    }
}
