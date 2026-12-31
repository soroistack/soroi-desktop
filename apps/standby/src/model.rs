//! The settings Standby edits. `Config` is one full set: what the system has now, or the user's draft.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Performance,
    Balanced,
    PowerSaver,
}

impl Profile {
    pub const ALL: [Profile; 3] = [Profile::Performance, Profile::Balanced, Profile::PowerSaver];

    /// The value TLP_PROFILE_AC and TLP_PROFILE_BAT take.
    pub fn key(self) -> &'static str {
        match self {
            Profile::Performance => "PRF",
            Profile::Balanced => "BAL",
            Profile::PowerSaver => "SAV",
        }
    }

    /// TLP also takes the legacy values AC and BAT.
    pub fn from_key(s: &str) -> Option<Profile> {
        match s.trim().trim_matches('"') {
            "PRF" | "AC" => Some(Profile::Performance),
            "BAL" | "BAT" => Some(Profile::Balanced),
            "SAV" => Some(Profile::PowerSaver),
            _ => None,
        }
    }

    /// The `tlp` command that switches to it.
    pub fn command(self) -> &'static str {
        match self {
            Profile::Performance => "performance",
            Profile::Balanced => "balanced",
            Profile::PowerSaver => "power-saver",
        }
    }

    /// The number TLP writes first in /run/tlp/last_pwr.
    pub fn from_index(n: u8) -> Option<Profile> {
        Profile::ALL.get(n as usize).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            Profile::Performance => "Performance",
            Profile::Balanced => "Balanced",
            Profile::PowerSaver => "Power saver",
        }
    }
}

/// Where the power comes from. Idle timers and lid actions can differ per source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Plugged = 0,
    Battery = 1,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Plugged, Source::Battery];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Dim = 0,
    Lock = 1,
    ScreenOff = 2,
    Suspend = 3,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::Dim, Step::Lock, Step::ScreenOff, Step::Suspend];

    pub fn label(self) -> &'static str {
        match self {
            Step::Dim => "Dim the screen",
            Step::Lock => "Lock",
            Step::ScreenOff => "Turn the screen off",
            Step::Suspend => "Suspend",
        }
    }
}

/// Timer choices in seconds. 0 is never.
pub const PRESETS: [u32; 15] = [0, 30, 60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 5400, 7200, 10800];

/// The next preset up or down from `secs`. A value between presets moves to the nearest one that way.
pub fn step_preset(secs: u32, dir: i32) -> u32 {
    // Never sits after the longest time, so + from the longest gives never and - from never gives the longest.
    let order = |s: u32| if s == 0 { u32::MAX } else { s };
    let mut list: Vec<u32> = PRESETS.to_vec();
    list.sort_by_key(|&s| order(s));
    let now = order(secs);
    if dir > 0 {
        list.into_iter().find(|&s| order(s) > now).unwrap_or(secs)
    } else {
        list.into_iter().rev().find(|&s| order(s) < now).unwrap_or(secs)
    }
}

pub fn duration(secs: u32) -> String {
    match secs {
        0 => "Never".into(),
        s if s < 60 => format!("{s} s"),
        s if s % 3600 == 0 => format!("{} h", s / 3600),
        s if s > 3600 && s % 1800 == 0 => format!("{}.5 h", s / 3600),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{} min {} s", s / 60, s % 60),
    }
}

/// Seconds per step and source. 0 is never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Idle(pub [[u32; 2]; 4]);

impl Idle {
    pub fn get(&self, step: Step, src: Source) -> u32 {
        self.0[step as usize][src as usize]
    }

    pub fn set(&mut self, step: Step, src: Source, secs: u32) {
        self.0[step as usize][src as usize] = secs;
    }
}

/// logind lid actions Standby offers. Other values show as they are and stay unless the user picks one.
pub const LID_ACTIONS: [(&str, &str); 5] =
    [("suspend", "Suspend"), ("lock", "Lock"), ("ignore", "Do nothing"), ("hibernate", "Hibernate"), ("poweroff", "Power off")];

/// Every value logind takes. The root helper accepts only these.
pub const LID_VALID: [&str; 12] = [
    "ignore",
    "poweroff",
    "reboot",
    "halt",
    "kexec",
    "suspend",
    "hibernate",
    "hybrid-sleep",
    "suspend-then-hibernate",
    "lock",
    "factory-reset",
    "sleep",
];

pub fn lid_label(key: &str) -> String {
    LID_ACTIONS.iter().find(|(k, _)| *k == key).map_or_else(|| key.replace('-', " "), |(_, l)| l.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lid {
    pub battery: String,
    pub plugged: String,
    pub docked: String,
}

impl Default for Lid {
    fn default() -> Self {
        Lid { battery: "suspend".into(), plugged: "suspend".into(), docked: "ignore".into() }
    }
}

/// Charge thresholds in percent: charging starts below `start` and stops at `stop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub start: u8,
    pub stop: u8,
}

/// What the battery firmware takes. Dell needs start 50..95, stop 55..100 and 5 points between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitRange {
    pub has_start: bool,
    pub start_min: u8,
    pub stop_min: u8,
    pub gap: u8,
}

impl LimitRange {
    pub const GENERIC: LimitRange = LimitRange { has_start: true, start_min: 0, stop_min: 20, gap: 1 };
    pub const DELL: LimitRange = LimitRange { has_start: true, start_min: 50, stop_min: 55, gap: 5 };

    /// A preset stop with the start 10 points under it, both moved into range.
    pub fn preset(&self, stop: u8) -> Limit {
        self.fit(Limit { start: stop.saturating_sub(10), stop })
    }

    /// Moves a limit into range. A changed stop pulls the start along, not the other way.
    pub fn fit(&self, l: Limit) -> Limit {
        let stop = l.stop.clamp(self.stop_min, 100);
        let start = if self.has_start { l.start.clamp(self.start_min, stop - self.gap) } else { 0 };
        Limit { start, stop }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub profile_ac: Option<Profile>,
    pub profile_bat: Option<Profile>,
    /// None charges to full.
    pub limit: Option<Limit>,
    pub cpu_watts: Option<u32>,
    pub zram_tuned: bool,
    pub idle: Idle,
    pub lid: Lid,
}

impl Config {
    /// True when the parts that need root differ.
    pub fn system_differs(&self, o: &Config) -> bool {
        self.profile_ac != o.profile_ac || self.profile_bat != o.profile_bat || self.limit != o.limit || self.cpu_watts != o.cpu_watts || self.zram_tuned != o.zram_tuned || self.lid != o.lid
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn idle_differs(&self, o: &Config) -> bool {
        self.idle != o.idle
    }

    /// The number of settings that differ, for the apply bar.
    pub fn changes(&self, o: &Config) -> usize {
        let idle = Step::ALL.iter().flat_map(|&s| Source::ALL.map(|src| (s, src))).filter(|&(s, src)| self.idle.get(s, src) != o.idle.get(s, src)).count();
        let lid = [self.lid.battery != o.lid.battery, self.lid.plugged != o.lid.plugged, self.lid.docked != o.lid.docked].iter().filter(|&&b| b).count();
        let system = [self.profile_ac != o.profile_ac, self.profile_bat != o.profile_bat, self.limit != o.limit, self.cpu_watts != o.cpu_watts, self.zram_tuned != o.zram_tuned].iter().filter(|&&b| b).count();
        idle + lid + system
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_step_through_never() {
        assert_eq!(step_preset(300, 1), 600);
        assert_eq!(step_preset(300, -1), 180);
        assert_eq!(step_preset(10800, 1), 0);
        assert_eq!(step_preset(0, -1), 10800);
        assert_eq!(step_preset(0, 1), 0);
        assert_eq!(step_preset(30, -1), 30);
        assert_eq!(step_preset(420, 1), 600);
        assert_eq!(step_preset(420, -1), 300);
    }

    #[test]
    fn durations_read_well() {
        assert_eq!(duration(0), "Never");
        assert_eq!(duration(30), "30 s");
        assert_eq!(duration(300), "5 min");
        assert_eq!(duration(3600), "1 h");
        assert_eq!(duration(5400), "1.5 h");
        assert_eq!(duration(90), "1 min 30 s");
    }

    #[test]
    fn dell_limits_stay_in_range() {
        let r = LimitRange::DELL;
        assert_eq!(r.preset(80), Limit { start: 70, stop: 80 });
        assert_eq!(r.preset(55), Limit { start: 50, stop: 55 });
        assert_eq!(r.fit(Limit { start: 90, stop: 92 }), Limit { start: 87, stop: 92 });
        assert_eq!(r.fit(Limit { start: 10, stop: 40 }), Limit { start: 50, stop: 55 });
    }
}
