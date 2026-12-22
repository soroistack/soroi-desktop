use eframe::egui::{Align, Align2, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use super::control::{self, Chip, Control};
use super::widgets::{self, Tile};
use crate::app::{App, Item};
use crate::audio::{Cmd, Device, Kind, State, Stream, Target};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar(ui, t, app);
    ui.add_space(18.0);
    if !app.s.connected {
        disconnected(ui, t, app);
        return;
    }
    let avail = ui.available_rect_before_wrap();
    if avail.width() < 700.0 {
        column(ui, avail, "all", |ui| {
            output_side(ui, t, app);
            ui.add_space(12.0);
            input_side(ui, t, app);
        });
        return;
    }
    let gap = 20.0;
    let w = ((avail.width() - gap) / 2.0).floor();
    let left = Rect::from_min_size(avail.min, vec2(w, avail.height()));
    let right = Rect::from_min_size(
        avail.min + vec2(w + gap, 0.0),
        vec2(avail.width() - w - gap, avail.height()),
    );
    column(ui, left, "output", |ui| output_side(ui, t, app));
    column(ui, right, "input", |ui| input_side(ui, t, app));
}

fn column(ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            add(ui);
            ui.add_space(14.0);
        });
}

fn output_side(ui: &mut Ui, t: &Theme, app: &mut App) {
    let s = app.s.clone();
    widgets::heading(ui, t, "Output devices", s.sinks.len());
    if s.sinks.is_empty() {
        widgets::empty(
            ui,
            t,
            Icon::Speaker,
            "No output devices. Check the card profiles.",
        );
    }
    for d in &s.sinks {
        control::card(ui, t, app, device(ui, &s, d, Kind::Sink));
    }
    ui.add_space(12.0);
    widgets::heading(ui, t, "Playing", s.playback.len());
    if s.playback.is_empty() {
        widgets::empty(ui, t, Icon::Speaker, "Nothing is playing");
    }
    for st in &s.playback {
        control::card(ui, t, app, stream(ui, &s, st, Kind::Playback));
    }
}

fn input_side(ui: &mut Ui, t: &Theme, app: &mut App) {
    let s = app.s.clone();
    let inputs: Vec<&Device> = s.sources.iter().filter(|d| !d.is_monitor).collect();
    widgets::heading(ui, t, "Input devices", inputs.len());
    if inputs.is_empty() {
        widgets::empty(
            ui,
            t,
            Icon::Mic,
            "No input devices. Check the card profiles.",
        );
    }
    for d in inputs {
        control::card(ui, t, app, device(ui, &s, d, Kind::Source));
    }
    ui.add_space(12.0);
    widgets::heading(ui, t, "Recording", s.record.len());
    if s.record.is_empty() {
        widgets::empty(ui, t, Icon::Mic, "Nothing is recording");
    }
    for st in &s.record {
        control::card(ui, t, app, stream(ui, &s, st, Kind::Record));
    }
}

fn device<'a>(ui: &Ui, s: &State, d: &'a Device, kind: Kind) -> Control<'a> {
    let target = Target {
        kind,
        index: d.index,
    };
    let default_name = if kind == Kind::Sink {
        &s.default_sink
    } else {
        &s.default_source
    };
    let chip = (d.ports.len() > 1).then(|| {
        let active = d.ports.iter().find(|p| Some(&p.name) == d.port.as_ref());
        let label = parts::fit(
            ui.painter(),
            active.map_or("Port", |p| p.desc.as_str()),
            W::Medium,
            12.0,
            150.0,
        );
        Chip {
            width: widgets::chip_width(ui.painter(), false, &label),
            label,
            icon: None,
            items: d
                .ports
                .iter()
                .map(|p| Item {
                    label: p.desc.clone(),
                    note: if p.plugged {
                        String::new()
                    } else {
                        "Not plugged in".into()
                    },
                    enabled: true,
                    selected: Some(&p.name) == d.port.as_ref(),
                    cmd: Some(Cmd::Port(target, p.name.clone())),
                })
                .collect(),
        }
    });
    Control {
        target,
        tile: Tile::Device(d.icon),
        name: &d.desc,
        detail: &d.detail,
        volume: &d.volume,
        channels: &d.channels,
        muted: d.muted,
        has_volume: true,
        paused: false,
        chip,
        default: Some((&d.name == default_name, Cmd::Default(kind, d.name.clone()))),
        input: kind == Kind::Source,
    }
}

fn stream<'a>(ui: &Ui, s: &State, st: &'a Stream, kind: Kind) -> Control<'a> {
    let target = Target {
        kind,
        index: st.index,
    };
    // Recording apps can also record what an output plays, through its monitor. Monitors come last.
    let mut devices: Vec<&Device> = if kind == Kind::Playback {
        s.sinks.iter().collect()
    } else {
        s.sources.iter().collect()
    };
    devices.sort_by_key(|d| d.is_monitor);
    let default_name = if kind == Kind::Playback {
        &s.default_sink
    } else {
        &s.default_source
    };
    let current = devices.iter().find(|d| d.index == st.device);
    let label = parts::fit(
        ui.painter(),
        current.map_or("Unknown", |d| d.desc.as_str()),
        W::Medium,
        12.0,
        160.0,
    );
    let chip = Chip {
        width: widgets::chip_width(ui.painter(), true, &label),
        label,
        icon: Some(widgets::device_icon(
            current.map_or(crate::audio::DeviceIcon::Speaker, |d| d.icon),
        )),
        items: devices
            .iter()
            .map(|d| Item {
                label: d.desc.clone(),
                note: if &d.name == default_name {
                    "Default".into()
                } else {
                    String::new()
                },
                enabled: true,
                selected: d.index == st.device,
                cmd: Some(Cmd::Move(target, d.index)),
            })
            .collect(),
    };
    Control {
        target,
        tile: Tile::App(&st.app),
        name: &st.app,
        detail: &st.title,
        volume: &st.volume,
        channels: &st.channels,
        muted: st.muted,
        has_volume: st.has_volume,
        paused: st.corked,
        chip: Some(chip),
        default: None,
        input: kind == Kind::Record,
    }
}

fn topbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let s = &app.s;
    let mut sub = Vec::new();
    if s.connected {
        if !s.server.is_empty() {
            sub.push(s.server.clone());
        }
        if s.rate > 0 {
            sub.push(format!("{} kHz", s.rate as f32 / 1000.0));
        }
    }
    let sub = sub.join(" · ");
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            parts::brand(ui.painter(), t, mark);
            ui.add_space(12.0);
            layout::title(ui, t, "Earshot", &sub, 240.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                let theme = parts::icon_button(
                    ui,
                    t,
                    Id::unique("theme"),
                    r,
                    Icon::Gear,
                    app.theme_menu,
                    false,
                )
                .on_hover_text("Settings");
                app.theme_button = theme.rect;
                if theme.clicked() {
                    app.theme_menu = !app.theme_menu;
                    app.menu = None;
                }
                if !app.s.cards.is_empty() {
                    profiles_button(ui, t, app);
                }
                status(ui, t, &app.s);
            });
        },
    );
}

/// Card profiles pick what a sound card offers: for example stereo or surround, or a Bluetooth codec.
fn profiles_button(ui: &mut Ui, t: &Theme, app: &mut App) {
    let key = Id::unique("profiles");
    let resp = parts::button(ui, t, "Profiles", Btn::Secondary, Some(Icon::Sliders))
        .on_hover_text("Sound card profiles");
    let items = || {
        let mut items = Vec::new();
        for c in &app.s.cards {
            items.push(Item {
                label: c.desc.clone(),
                note: String::new(),
                enabled: false,
                selected: false,
                cmd: None,
            });
            for p in &c.profiles {
                items.push(Item {
                    label: p.desc.clone(),
                    note: if p.available {
                        String::new()
                    } else {
                        "Unavailable".into()
                    },
                    enabled: p.available,
                    selected: c.active.as_ref() == Some(&p.name),
                    cmd: Some(Cmd::Profile(c.index, p.name.clone())),
                });
            }
        }
        items
    };
    let mut clicked = resp.clicked();
    if app.open_request.as_deref() == Some("profiles") {
        app.open_request = None;
        clicked = true;
    }
    if clicked {
        let list = items();
        app.toggle_menu(key, resp.rect, 400.0, list);
    } else if app.menu_open(key) {
        let list = items();
        app.update_menu(key, resp.rect, || list);
    }
}

fn status(ui: &mut Ui, t: &Theme, s: &State) {
    let (dot, label) = if s.connected {
        (t.foam, "Connected")
    } else {
        (t.gold, "Connecting")
    };
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ts.x + 16.0, 20.0), Sense::hover());
    let r = parts::text(
        &p,
        rect.right_center(),
        Align2::RIGHT_CENTER,
        label,
        W::Medium,
        12.0,
        t.muted,
    );
    p.circle_filled(pos2(r.min.x - 11.5, r.center().y), 3.5, dot);
}

fn disconnected(ui: &mut Ui, t: &Theme, app: &App) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter();
    let c = rect.center() - vec2(0.0, 40.0);
    parts::icon(p, c - vec2(0.0, 44.0), Icon::Waves, 36.0, t.muted);
    let (title, body) = match &app.s.error {
        Some(e) => ("Not connected", e.clone()),
        None => (
            "Connecting",
            if cfg!(target_os = "macos") {
                "Reading Core Audio devices"
            } else {
                "Looking for PipeWire or PulseAudio"
            }
            .to_string(),
        ),
    };
    parts::text(
        p,
        c,
        Align2::CENTER_CENTER,
        title,
        W::SemiBold,
        16.0,
        t.text,
    );
    let at = c + vec2(0.0, 26.0);
    let bottom = layout::centered(p, at, &body, W::Medium, 13.0, t.subtle, rect.width());
    if app.s.error.is_some() {
        parts::text(
            p,
            pos2(c.x, bottom + 14.0),
            Align2::CENTER_CENTER,
            "Earshot tries again every 2 seconds.",
            W::Medium,
            12.0,
            t.muted,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
    }
}
