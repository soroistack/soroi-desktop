//! Fixed sample data for `--demo` and `--preview`, so screenshots never show real windows or networks.

use std::sync::Arc;

use tiny_skia::{PathBuilder, Pixmap};

use crate::model::{
    Agenda, Battery, Charge, Hypr, Icon, Link, Menu, MenuEntry, Model, Monitor, Net, Notify, TrayItem, Updates,
    Urgency, Volume, Workspace,
};
use crate::render::paint::{Rgba, circle, fill, rounded, stroke};

/// The output name the demo workspaces belong to. Demo bars draw as if they were on it.
pub const OUTPUT: &str = "DEMO";

fn icon(draw: impl Fn(&mut Pixmap)) -> Arc<Icon> {
    let mut pm = Pixmap::new(32, 32).expect("icon size");
    draw(&mut pm);
    Arc::new(Icon { width: 32, height: 32, rgba: pm.take() })
}

fn tray() -> Vec<TrayItem> {
    let bubble = icon(|pm| {
        if let Some(p) = rounded(3.0, 5.0, 26.0, 19.0, 7.0) {
            fill(pm, &p, Rgba(0.77, 0.65, 0.91, 1.0));
        }
        let mut b = PathBuilder::new();
        b.move_to(9.0, 22.0);
        b.line_to(8.0, 29.0);
        b.line_to(16.0, 22.0);
        b.close();
        if let Some(p) = b.finish() {
            fill(pm, &p, Rgba(0.77, 0.65, 0.91, 1.0));
        }
    });
    let cloud = icon(|pm| {
        circle(pm, 16.0, 16.0, 12.0, Rgba(0.61, 0.81, 0.85, 1.0));
        let mut b = PathBuilder::new();
        b.move_to(10.0, 16.5);
        b.line_to(14.5, 21.0);
        b.line_to(22.5, 12.0);
        if let Some(p) = b.finish() {
            stroke(pm, &p, 3.2, Rgba(0.1, 0.09, 0.14, 1.0));
        }
    });
    vec![
        TrayItem {
            key: "demo/chat".into(),
            title: "Chat".into(),
            icon: Some(bubble),
            needs_attention: true,
            has_menu: true,
            is_menu: false,
        },
        TrayItem {
            key: "demo/sync".into(),
            title: "Sync is up to date".into(),
            icon: Some(cloud),
            needs_attention: false,
            has_menu: true,
            is_menu: false,
        },
    ]
}

pub fn model() -> Model {
    let ws = |id: i32, windows: u32, urgent: bool| Workspace {
        id,
        name: id.to_string(),
        monitor: OUTPUT.into(),
        windows,
        urgent,
    };
    Model {
        hypr: Hypr {
            workspaces: vec![ws(1, 2, false), ws(2, 1, false), ws(3, 3, false), ws(5, 1, true), ws(8, 0, false)],
            monitors: vec![Monitor {
                name: OUTPUT.into(),
                active_workspace: 3,
                focused: true,
                title: "notes.md · ~/projects/skyline · Editor".into(),
                class: "editor".into(),
            }],
        },
        net: Some(Net {
            link: Link::Wifi { ssid: "Harbour".into(), signal: 78 },
            device: "wlan0".into(),
            address: "192.168.1.24/24".into(),
            gateway: "192.168.1.1".into(),
            down: 1_840_000.0,
            up: 96_000.0,
        }),
        battery: Some(Battery { percent: 64.0, charge: Charge::Discharging, minutes: Some(197) }),
        backlight: Some(60),
        volume: Some(Volume { percent: 45, muted: false }),
        notify: Some(Notify { paused: false, waiting: 0 }),
        updates: Some(Updates { repo: 12, aur: 3 }),
        agenda: Some(Agenda {
            text: "14:00  Design review".into(),
            urgency: Urgency::Soon,
            lines: vec![
                "#Today".into(),
                "~09:30  Standup".into(),
                "14:00  Design review".into(),
                "18:30  Climbing".into(),
                "#Tomorrow".into(),
                "10:00  Planning".into(),
            ],
        }),
        tray: tray(),
        clock: String::new(),
        show_speed: false,
        show_time: false,
    }
}

pub fn menu() -> Menu {
    let item = |id: i32, label: &str| MenuEntry::Item { id, label: label.into(), enabled: true, check: None, depth: 0 };
    Menu {
        item: "demo/chat".into(),
        entries: vec![
            item(1, "Open Chat"),
            MenuEntry::Item { id: 2, label: "Do not disturb".into(), enabled: true, check: Some(true), depth: 0 },
            MenuEntry::Separator,
            MenuEntry::Heading { label: "Status".into(), depth: 0 },
            MenuEntry::Item { id: 3, label: "Active".into(), enabled: true, check: None, depth: 1 },
            MenuEntry::Item { id: 4, label: "Away".into(), enabled: false, check: None, depth: 1 },
            MenuEntry::Separator,
            item(5, "Quit"),
        ],
    }
}
