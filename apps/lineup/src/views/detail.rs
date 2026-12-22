use eframe::egui::{Align, Align2, Layout, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use soroi_desktop_brightness::{Control, State};

use super::list::glyph;
use super::{LABEL_W, card, clipped, info_row, section};
use crate::app::App;
use crate::hypr::model::{Mode, Monitor, hz_label};
use crate::layout::{self, Setup, scale_label, scales_for};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

enum Act {
    Toggle,
    Mode(Mode),
    Scale(f64),
    Transform(u8),
    Mirror(Option<String>),
    Vrr(bool),
    Light(Control, u32),
    Move(i32),
    Undo,
}

const ROTATIONS: [(u8, &str); 4] = [(0, "Normal"), (1, "90°"), (2, "180°"), (3, "270°")];

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    card(ui, t, rect);
    let Some(name) = app.selected.clone() else { return };
    let (Some(m), Some(s)) = (app.monitor(&name).cloned(), app.setup(&name).cloned()) else { return };
    let changed = app.changed(&name);
    let last_on = s.placed() && app.placed_count() <= 1;
    let order = layout::row_order(&app.draft);
    let pos = order.iter().position(|n| *n == name);
    let mirror_targets: Vec<(String, String)> = app
        .draft
        .iter()
        .filter(|(n, o)| *n != name && o.placed())
        .filter_map(|(n, _)| app.monitor(n).map(|m| (n.clone(), m.label())))
        .collect();
    let mirrored_by_others = app.draft.iter().any(|(_, o)| o.on && o.mirror.as_deref() == Some(name.as_str()));
    let caps = app.caps();
    let light = app.brightness(&name);
    let mut acts = Vec::new();

    let body = rect.shrink2(vec2(20.0, 14.0));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        header(ui, t, &m, &s, changed, last_on, &mut acts);
        ui.add_space(10.0);
        ScrollArea::vertical().id_salt("detail").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if s.on {
                section(ui, t, "Picture", None);
                match &light {
                    Some(State::Ready { control, percent }) => field(ui, t, "Brightness", |ui| {
                        let w = (ui.available_width() - 56.0).clamp(120.0, 320.0);
                        let (_, new) = parts::slider(ui, t, *percent as f32 / 100.0, w);
                        let shown = new.map_or(*percent, |v| (v * 100.0).round() as u32);
                        if let Some(v) = new.map(|v| (v * 100.0).round() as u32).filter(|v| v != percent) {
                            acts.push(Act::Light(control.clone(), v));
                        }
                        ui.add_space(10.0);
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::hover());
                        parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &format!("{shown}%"), W::Mono, 12.0, t.text);
                    }),
                    Some(State::Blocked(why)) => {
                        field(ui, t, "Brightness", |ui| {
                            parts::chip(ui, t, "Not available", false, false);
                        });
                        wrapped_note(ui, t, why);
                    }
                    None => {}
                }
                field(ui, t, "Resolution", |ui| {
                    for (w, h) in m.resolutions() {
                        let on = s.mode.w == w && s.mode.h == h;
                        let label = if (w, h) == (m.best_mode().w, m.best_mode().h) { format!("{w}x{h} native") } else { format!("{w}x{h}") };
                        if parts::chip(ui, t, &label, on, true).clicked() && !on {
                            let rates = m.rates(w, h);
                            let near = rates.iter().min_by(|a, b| (a.hz - s.mode.hz).abs().total_cmp(&(b.hz - s.mode.hz).abs()));
                            let pick = if s.mode.hz >= rates.first().map_or(0.0, |r| r.hz) - 0.5 { rates.first() } else { near };
                            if let Some(mode) = pick {
                                acts.push(Act::Mode(*mode));
                            }
                        }
                    }
                });
                field(ui, t, "Refresh rate", |ui| {
                    for mode in m.rates(s.mode.w, s.mode.h) {
                        let on = mode.same(&s.mode);
                        if parts::chip(ui, t, &format!("{} Hz", hz_label(mode.hz)), on, true).clicked() && !on {
                            acts.push(Act::Mode(mode));
                        }
                    }
                });
                let scales = scale_options(&m, s.mode);
                if caps.scale {
                    field(ui, t, "Scale", |ui| {
                        for sc in &scales {
                            let on = (sc - s.scale).abs() < 0.001;
                            if parts::chip(ui, t, &scale_label(*sc), on, true).clicked() && !on {
                                acts.push(Act::Scale(*sc));
                            }
                        }
                        if !scales.iter().any(|sc| (sc - s.scale).abs() < 0.001) {
                            parts::chip(ui, t, &scale_label(s.scale), true, false).on_hover_text("Set outside Lineup");
                        }
                    });
                }
                let r = s.rect();
                note(ui, t, &format!("Room like a {}x{} screen", r.w, r.h));
                if caps.rotate {
                    field(ui, t, "Rotation", |ui| {
                        for (v, label) in ROTATIONS {
                            let on = s.transform & 3 == v && s.transform < 4;
                            if parts::chip(ui, t, label, on, true).clicked() && !on {
                                acts.push(Act::Transform(v));
                            }
                        }
                    });
                }
                if m.vrr_capable {
                    field(ui, t, "Adaptive sync", |ui| {
                        if parts::switch(ui, t, s.vrr, true).on_hover_text("VRR: the screen follows the frame rate of games and video").clicked() {
                            acts.push(Act::Vrr(!s.vrr));
                        }
                    });
                }
                if caps.mirror && !mirror_targets.is_empty() && !mirrored_by_others {
                    ui.add_space(8.0);
                    section(ui, t, "Mirror", None);
                    field(ui, t, "Show", |ui| {
                        if parts::chip(ui, t, "Own picture", s.mirror.is_none(), true).clicked() && s.mirror.is_some() {
                            acts.push(Act::Mirror(None));
                        }
                        for (n, label) in &mirror_targets {
                            let on = s.mirror.as_deref() == Some(n.as_str());
                            if parts::chip(ui, t, &format!("Same as {label}"), on, true).clicked() && !on {
                                acts.push(Act::Mirror(Some(n.clone())));
                            }
                        }
                    });
                }
                if let (Some(i), None) = (pos, &s.mirror) {
                    ui.add_space(8.0);
                    section(ui, t, "Place", Some(&format!("{} of {} from the left", i + 1, order.len())));
                    field(ui, t, "Order", |ui| {
                        let left = parts::button(ui, t, "Left", Btn::Secondary, Some(Icon::Left), Some("Ctrl ←"));
                        if left.clicked() && i > 0 {
                            acts.push(Act::Move(-1));
                        }
                        let right = parts::button(ui, t, "Right", Btn::Secondary, Some(Icon::Right), Some("Ctrl →"));
                        if right.clicked() && i + 1 < order.len() {
                            acts.push(Act::Move(1));
                        }
                    });
                    info_row(ui, t, "Top left corner", &format!("{}, {}", s.x, s.y), true);
                }
            } else {
                section(ui, t, "Off", None);
                note(ui, t, "This screen gets no picture. Turn it on to set it up.");
            }
            ui.add_space(10.0);
            section(ui, t, "Hardware", None);
            facts(ui, t, &m);
            if changed {
                ui.add_space(12.0);
                if parts::button(ui, t, "Undo changes to this screen", Btn::Ghost, Some(Icon::Undo), None).clicked() {
                    acts.push(Act::Undo);
                }
            }
            ui.add_space(70.0);
        });
    });

    for a in acts {
        let best = m.best_mode();
        match a {
            Act::Toggle => app.toggle_on(&name),
            Act::Mode(mode) => app.change(&name, |s| {
                s.mode = mode;
                let options = scale_options(&m, mode);
                if !options.iter().any(|sc| (sc - s.scale).abs() < 0.001) {
                    s.scale = nearest_scale(&options, s.scale);
                }
            }),
            Act::Scale(sc) => app.change(&name, |s| s.scale = sc),
            Act::Transform(v) => app.change(&name, |s| s.transform = v),
            Act::Vrr(v) => app.change(&name, |s| s.vrr = v),
            Act::Light(control, v) => app.set_brightness(&name, control, v),
            Act::Mirror(target) => app.change(&name, |s| {
                s.mirror = target;
                if s.mode.w == 0 {
                    s.mode = best;
                }
            }),
            Act::Move(dir) => app.reorder(&name, dir),
            Act::Undo => {
                let live = Setup::of(&m);
                app.change(&name, |s| *s = live);
            }
        }
    }
}

/// GNOME lists the scales each mode takes. Other desktops take Lineup's own list.
fn scale_options(m: &Monitor, mode: Mode) -> Vec<f64> {
    match m.scales_for(&mode) {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ => scales_for(mode),
    }
}

fn nearest_scale(options: &[f64], want: f64) -> f64 {
    options.iter().copied().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap_or(1.0)
}

fn header(ui: &mut Ui, t: &Theme, m: &Monitor, s: &Setup, changed: bool, last_on: bool, acts: &mut Vec<Act>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    glyph(&p, t, pos2(r.min.x + 22.0, r.center().y), s, m.internal(), true);
    let x = r.min.x + 54.0;
    let w = r.width() - 54.0 - 120.0;
    let title_w = if changed { w - 72.0 } else { w };
    let title = clipped(ui, pos2(x, r.center().y - 10.0), &m.label(), W::Bold, 17.0, t.text, title_w);
    let mut sub = vec![m.name.clone()];
    if !m.make.is_empty() && !m.internal() {
        sub.push(m.make.trim_end_matches('.').to_string());
    }
    if let Some(d) = m.diagonal_in() {
        sub.push(format!("{d:.1} inch"));
    }
    clipped(ui, pos2(x, r.center().y + 12.0), &sub.join(" · "), W::Medium, 12.0, t.muted, w);
    if changed {
        let at = pos2(title.max.x + 18.0, title.center().y);
        p.circle_filled(at, 3.0, t.gold);
        parts::text(&p, at + vec2(8.0, 0.0), Align2::LEFT_CENTER, "Not applied", W::Medium, 11.5, t.readable(t.gold, t.surface));
    }
    let sw = eframe::egui::Rect::from_min_size(pos2(r.max.x - 34.0, r.center().y - 10.0), vec2(34.0, 20.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(sw));
    let tip = if last_on { "One screen must stay on" } else { "Ctrl+D" };
    if parts::switch(&mut child, t, s.on, !last_on).on_hover_text(tip).clicked() {
        acts.push(Act::Toggle);
    }
    parts::text(&p, pos2(sw.min.x - 10.0, sw.center().y), Align2::RIGHT_CENTER, if s.on { "On" } else { "Off" }, W::SemiBold, 12.0, t.subtle);
}

/// Label in the left column, chips or controls wrapping on the right.
fn field(ui: &mut Ui, t: &Theme, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 34.0), Sense::hover());
        parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.set_min_height(34.0);
            add(ui);
        });
    });
    ui.add_space(4.0);
}

fn note(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x + LABEL_W, r.min.y + 4.0), Align2::LEFT_TOP, s, W::Medium, 11.5, t.muted);
    ui.add_space(4.0);
}

/// A muted note under a field that wraps to the panel width.
fn wrapped_note(ui: &mut Ui, t: &Theme, s: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(LABEL_W);
        let w = ui.available_width();
        ui.vertical(|ui| {
            ui.set_max_width(w);
            ui.add(eframe::egui::Label::new(eframe::egui::RichText::new(s).font(crate::theme::font(W::Medium, 11.5)).color(t.muted)).wrap());
        });
    });
    ui.add_space(8.0);
}

fn facts(ui: &mut Ui, t: &Theme, m: &Monitor) {
    if !m.make.is_empty() {
        info_row(ui, t, "Maker", &m.make, false);
    }
    if !m.model.is_empty() {
        info_row(ui, t, "Model", &m.model, false);
    }
    if !m.serial.is_empty() {
        info_row(ui, t, "Serial", &m.serial, true);
    }
    if let Some(d) = m.diagonal_in() {
        info_row(ui, t, "Size", &format!("{d:.1} inch, {} x {} mm", m.phys_mm.0, m.phys_mm.1), false);
    }
    if let Some(ppi) = m.ppi() {
        info_row(ui, t, "Pixel density", &format!("{ppi:.0} pixels per inch"), false);
    }
    let modes = m.modes.len();
    info_row(ui, t, "Modes", &format!("{modes} offered, best {}", label(m.best_mode())), false);
    if !m.format.is_empty() {
        info_row(ui, t, "Color format", &m.format, true);
    }
    info_row(ui, t, "HDR", if m.hdr { "Supported" } else { "No" }, false);
    if let Some(ws) = &m.workspace {
        info_row(ui, t, "Workspace", ws, true);
    }
}

fn label(mode: Mode) -> String {
    format!("{}x{} @ {} Hz", mode.w, mode.h, hz_label(mode.hz))
}
