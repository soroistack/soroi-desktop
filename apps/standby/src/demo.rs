//! Made-up machine for screenshots. Apply changes it in memory only.

use std::sync::{Arc, Mutex};

use crate::model::{Config, Idle, Lid, Limit, LimitRange, Profile, Source, Step};
use crate::poller::Snapshot;
use crate::sys::battery::{Battery, parse_charge_types};
use crate::sys::{logind, tlp};

pub type Shared = Arc<Mutex<Snapshot>>;

pub fn shared() -> Shared {
    let mut idle = Idle::default();
    for (step, plugged, battery) in [(Step::Dim, 0, 120), (Step::Lock, 600, 300), (Step::ScreenOff, 900, 420), (Step::Suspend, 0, 1800)] {
        idle.set(step, Source::Plugged, plugged);
        idle.set(step, Source::Battery, battery);
    }
    let limit = Limit { start: 70, stop: 80 };
    let battery = Battery {
        name: "BAT0".into(),
        percent: 76,
        status: "Discharging".into(),
        health: Some(0.87),
        capacity: Some((47.9, 55.0, "Wh")),
        cycles: Some(214),
        model: "SMP DELL J7H5M24".into(),
        power_w: Some(6.4),
        charge_types: parse_charge_types("Trickle Fast Standard Adaptive [Custom]"),
        thresholds: Some(limit),
        range: Some(LimitRange::DELL),
    };
    Arc::new(Mutex::new(Snapshot {
        battery: Some(battery),
        on_ac: Some(false),
        tlp: tlp::State { installed: true, profile_ac: Some(Profile::Performance), profile_bat: Some(Profile::Balanced), now: Some((Profile::Balanced, true)), overridden: Vec::new() },
        logind: logind::State { lid: Some(Lid::default()), can_hibernate: false },
        idle_file: true,
        idle_running: true,
        awake: false,
        platform_profile: Some("balanced".into()),
        config: Config {
            profile_ac: Some(Profile::Performance),
            profile_bat: Some(Profile::Balanced),
            limit: Some(limit),
            idle,
            lid: Lid::default(),
        },
        system_theme: None,
    }))
}
