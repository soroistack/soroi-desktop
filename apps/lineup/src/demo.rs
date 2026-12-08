//! Made-up screens for `--demo`, so screenshots never show this machine. Apply changes them in memory.

use std::sync::{Arc, Mutex};

use crate::hypr::model::{Mode, Monitor};
use crate::hypr::ports::Port;
use crate::hypr::sidecar::Remembered;
use crate::layout::Setup;
use crate::screens::brightness::{Control, State};

pub struct Demo {
    pub monitors: Vec<Monitor>,
    pub remembered: Vec<Remembered>,
    pub light: Vec<(String, u32)>,
}

pub type Shared = Arc<Mutex<Demo>>;

fn modes(list: &[(u32, u32, f64)]) -> Vec<Mode> {
    list.iter().map(|&(w, h, hz)| Mode { w, h, hz }).collect()
}

#[allow(clippy::too_many_arguments)]
fn monitor(name: &str, make: &str, model: &str, serial: &str, ms: Vec<Mode>, at: (i32, i32), scale: f64, mm: (u32, u32)) -> Monitor {
    let description = format!("{make} {model} {serial}").trim().to_string();
    Monitor {
        name: name.into(),
        description,
        make: make.into(),
        model: model.into(),
        serial: serial.into(),
        mode: ms[0],
        modes: ms,
        x: at.0,
        y: at.1,
        scale,
        transform: 0,
        disabled: false,
        focused: false,
        dpms: true,
        vrr: false,
        vrr_capable: true,
        hdr: false,
        phys_mm: mm,
        workspace: None,
        mirror_of: None,
        format: "XRGB8888".into(),
        backend: "drm".into(),
        ..Default::default()
    }
}

pub fn shared() -> Shared {
    let mut laptop = monitor(
        "eDP-1",
        "BOE",
        "0x0BCA",
        "",
        modes(&[(2560, 1600, 120.0), (2560, 1600, 60.0), (1920, 1200, 60.0)]),
        (0, 0),
        1.6,
        (302, 189),
    );
    laptop.disabled = true;
    let mut main = monitor(
        "DP-1",
        "Dell Inc.",
        "DELL U2723QE",
        "7HLM2T3",
        modes(&[(3840, 2160, 60.0), (3840, 2160, 59.94), (3840, 2160, 30.0), (2560, 1440, 59.95), (1920, 1080, 60.0)]),
        (0, 0),
        1.5,
        (597, 336),
    );
    main.focused = true;
    main.workspace = Some("1".into());
    main.vrr_capable = false;
    let mut side = monitor(
        "DP-3",
        "LG Electronics",
        "LG ULTRAGEAR",
        "104NTKF2X731",
        modes(&[(2560, 1440, 165.0), (2560, 1440, 143.97), (2560, 1440, 120.0), (2560, 1440, 59.95), (1920, 1080, 119.88), (1920, 1080, 60.0)]),
        (2560, 0),
        1.0,
        (597, 336),
    );
    side.vrr = true;
    side.workspace = Some("2".into());
    side.hdr = true;
    let mut tall = monitor(
        "HDMI-A-1",
        "BNQ",
        "BenQ GW2480",
        "ETK1L01234SL0",
        modes(&[(1920, 1080, 60.0), (1920, 1080, 50.0), (1280, 720, 60.0)]),
        (5120, -240),
        1.0,
        (527, 296),
    );
    tall.transform = 1;
    tall.workspace = Some("3".into());
    let remembered = vec![Remembered {
        output: "desc:Samsung Electric Company Odyssey G9 H4ZR600123".into(),
        file: crate::hypr::sidecar::FILE,
        mode: Some(Mode { w: 5120, h: 1440, hz: 240.0 }),
        position: Some("0x0".into()),
        disabled: false,
    }];
    let light = vec![("eDP-1".into(), 80), ("DP-1".into(), 65), ("DP-3".into(), 40)];
    Arc::new(Mutex::new(Demo { monitors: vec![laptop, main, side, tall], remembered, light }))
}

/// The tall screen stands for one that does not answer DDC/CI.
pub fn brightness(d: &Demo, m: &Monitor) -> State {
    match d.light.iter().find(|(n, _)| *n == m.name) {
        Some((_, p)) => State::Ready { control: Control::Demo, percent: *p },
        None => State::Blocked("This screen does not answer. Turn on DDC/CI in the screen's own menu.".into()),
    }
}

pub fn set_brightness(d: &mut Demo, name: &str, percent: u32) {
    if let Some(l) = d.light.iter_mut().find(|(n, _)| n == name) {
        l.1 = percent;
    }
}

pub fn ports(d: &Demo) -> Vec<Port> {
    let mut out: Vec<Port> = d.monitors.iter().map(|m| Port { name: m.name.clone(), connected: true }).collect();
    out.insert(2, Port { name: "DP-2".into(), connected: false });
    out.push(Port { name: "DP-4".into(), connected: false });
    out
}

/// What Hyprland would do with the setups.
pub fn apply(d: &mut Demo, setups: &[(String, Setup)]) {
    for (name, s) in setups {
        let Some(m) = d.monitors.iter_mut().find(|m| &m.name == name) else { continue };
        m.disabled = !s.on;
        m.mode = s.mode;
        m.scale = s.scale;
        m.transform = s.transform;
        m.vrr = s.vrr;
        m.mirror_of = s.mirror.clone();
        if s.placed() {
            m.x = s.x;
            m.y = s.y;
        }
        if m.disabled {
            m.workspace = None;
        }
    }
}
