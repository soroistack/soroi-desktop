use eframe::egui::{Align2, Color32, CornerRadius, Id, Painter, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::keyboard::value_label;
use super::{notice, page_head, para, row, section, wrapped};
use crate::app::App;
use crate::sys::light::{self, Mode, Night, State};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};
use crate::worker::Change;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Brightness and night light", "Screen brightness, and warmer colors in the evening so screens are easier on the eyes.");
    let Some(s) = app.snap.clone() else { return };

    section(ui, t, "Brightness", None);
    if s.screens.is_empty() {
        para(ui, t, "No screen here has a brightness Tailor can change.");
    }
    for (i, sc) in s.screens.iter().enumerate() {
        // In a narrow row the control goes under the name.
        let narrow = ui.available_width() < super::NARROW_ROW;
        let (ctrl_x, under) = if narrow { (46.0, 44.0) } else { (super::LABEL_W, 0.0) };
        let ctrl_w = ui.available_width() - ctrl_x - 12.0;
        let why = match &sc.state {
            State::Blocked(why) => Some(wrapped(ui, why, W::Medium, 12.0, t.muted, ctrl_w)),
            State::Ready { .. } => None,
        };
        let h = why.as_ref().map_or(60.0, |g| (g.size().y + 24.0).max(60.0));
        let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), under + h), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(full, CornerRadius::same(8), t.overlay);
        let r = if narrow { Rect::from_min_size(full.min, vec2(full.width(), 60.0)) } else { full };
        let ic = if sc.internal { Icon::Laptop } else { Icon::Monitor };
        parts::icon(&p, pos2(r.min.x + 24.0, r.center().y), ic, 18.0, t.subtle);
        parts::text(&p, pos2(r.min.x + 46.0, r.center().y - 9.0), Align2::LEFT_CENTER, &sc.label, W::SemiBold, 13.0, t.text);
        parts::text(&p, pos2(r.min.x + 46.0, r.center().y + 9.0), Align2::LEFT_CENTER, &sc.detail, W::Medium, 11.0, t.muted);
        let ctrl = Rect::from_min_max(full.min + vec2(ctrl_x, under), full.max - vec2(12.0, 0.0));
        match (why, sc.percent()) {
            (Some(g), _) => p.galley(pos2(ctrl.min.x, ctrl.center().y - g.size().y / 2.0), g, t.muted),
            (None, Some(percent)) => {
                ui.scope_builder(UiBuilder::new().max_rect(ctrl).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)), |ui| {
                    parts::icon(ui.painter(), ui.cursor().min + vec2(8.0, 30.0), Icon::Sun, 12.0, t.muted);
                    ui.add_space(22.0);
                    let w = (ctrl.width() - 140.0).clamp(160.0, 420.0);
                    let v = parts::slider(ui, t, Id::unique(("bright", i)), w, percent as f32, parts::Span(1.0, 100.0, 1.0), None);
                    value_label(ui, t, &format!("{}%", v.value as u32));
                    if v.changed || v.released {
                        app.brightness(i, v.value as u32, v.released);
                    }
                });
            }
            (None, None) => {}
        }
        ui.add_space(8.0);
    }

    section(ui, t, "Night light", if s.sunset_running { Some("Running") } else { None });
    if !s.sunset_installed {
        let busy = app.busy;
        // Only Arch has hyprsunset in its repositories. Debian and Ubuntu do not package it.
        if !crate::sys::has("pacman") {
            notice(ui, t, t.gold, "Night light runs hyprsunset, which is not installed. Build it from github.com/hyprwm/hyprsunset.", None);
        } else if notice(ui, t, t.gold, "Night light runs hyprsunset, which is not installed.", Some("Install hyprsunset")) && !busy {
            app.change(|_| {}, Change::InstallSunset);
        }
    }
    let n = s.night.clone();
    row(ui, t, "Night light", "On a schedule, it turns on in the evening and off in the morning.", |ui| {
        for m in Mode::ALL {
            if parts::chip(ui, t, m.label(), n.mode == m).clicked() && n.mode != m {
                set_night(app, Night { mode: m, ..n.clone() });
            }
        }
    });
    if n.mode == Mode::Schedule {
        row(ui, t, "Turns on at", "", |ui| {
            let d = parts::stepper(ui, t, &light::hhmm(n.from), 64.0);
            if d != 0 {
                set_night(app, Night { from: shift(n.from, d), ..n.clone() });
            }
        });
        row(ui, t, "Turns off at", "", |ui| {
            let d = parts::stepper(ui, t, &light::hhmm(n.to), 64.0);
            if d != 0 {
                set_night(app, Night { to: shift(n.to, d), ..n.clone() });
            }
        });
    }
    row(ui, t, "Warmth", "Lower is warmer. 6500 K is no change. Drag to preview it while night light runs.", |ui| {
        let track = |p: &Painter, bar: Rect| warm_track(p, bar);
        let v = parts::slider(ui, t, Id::unique("kelvin"), 300.0, n.temperature as f32, parts::Span(2500.0, 6500.0, 100.0), Some(&track));
        value_label(ui, t, &format!("{} K", v.value as u32));
        if v.changed {
            app.night_preview(v.value as u32);
        }
        if v.released {
            let temp = v.value as u32;
            set_night(app, Night { temperature: temp, ..n.clone() });
        }
    });
}

/// Moves a time by 30 minutes, around midnight.
fn shift(min: u32, dir: i32) -> u32 {
    ((min as i32 + dir * 30).rem_euclid(24 * 60)) as u32
}

fn set_night(app: &mut App, n: Night) {
    let c = Change::Night(n.clone());
    app.change(|x| x.night = n, c);
}

fn kelvin_color(k: f32) -> Color32 {
    let f = ((k - 2500.0) / 4000.0).clamp(0.0, 1.0);
    let warm = [255.0, 138.0, 18.0];
    let cool = [255.0, 249.0, 240.0];
    let c = |i: usize| (warm[i] + (cool[i] - warm[i]) * f) as u8;
    Color32::from_rgb(c(0), c(1), c(2))
}

fn warm_track(p: &Painter, bar: Rect) {
    let n = 24;
    let w = bar.width() / n as f32;
    for k in 0..n {
        let r = Rect::from_min_size(pos2(bar.min.x + k as f32 * w, bar.min.y), vec2(w + 0.5, bar.height()));
        let round = match k {
            0 => CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 },
            _ if k == n - 1 => CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 },
            _ => CornerRadius::ZERO,
        };
        p.rect_filled(r, round, kelvin_color(2500.0 + 4000.0 * (k as f32 + 0.5) / n as f32));
    }
}
