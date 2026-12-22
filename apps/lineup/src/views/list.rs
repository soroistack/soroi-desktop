use eframe::egui::{Align2, CornerRadius, CursorIcon, Painter, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::{card, clipped, section};
use crate::app::App;
use crate::hypr::model::{Monitor, hz_label};
use crate::hypr::sidecar::Remembered;
use crate::layout::{Setup, logical_size};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, layout};

enum Act {
    Select(String),
    Toggle(String),
    Forget(Remembered),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    card(ui, t, rect);
    let Some(snap) = app.snap.clone() else { return };
    if snap.error.is_some() {
        return;
    }
    let body = rect.shrink2(vec2(14.0, 8.0));
    let mut acts = Vec::new();
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ScrollArea::vertical().id_salt("screens").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            section(ui, t, "Screens", Some(&snap.monitors.len().to_string()));
            for name in app.order() {
                let (Some(m), Some(s)) = (app.monitor(&name), app.setup(&name)) else { continue };
                let last_on = s.placed() && app.placed_count() <= 1;
                screen_row(ui, t, m, s, app.selected.as_deref() == Some(name.as_str()), app.changed(&name), last_on, &mut acts);
            }
            ui.add_space(12.0);
            let empty = snap.ports.iter().filter(|p| !p.connected).count();
            if !snap.ports.is_empty() {
                section(ui, t, "Ports", Some(&if empty == 0 { "all in use".into() } else { format!("{empty} empty") }));
                for port in &snap.ports {
                    let m = snap.monitors.iter().find(|m| m.name == port.name);
                    port_row(ui, t, &port.name, port.kind(), port.connected, m);
                }
                ui.add_space(12.0);
            }
            if !snap.remembered.is_empty() {
                section(ui, t, "Remembered", Some("not plugged in"));
                for r in &snap.remembered {
                    remembered_row(ui, t, r, app.busy.is_none(), &mut acts);
                }
            }
        });
    });
    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Select(n) => app.selected = Some(n),
            Act::Toggle(n) => {
                app.selected = Some(n.clone());
                app.toggle_on(&n);
            }
            Act::Forget(r) => app.forget(&ctx, &r),
        }
    }
}

/// A small outline in the screen's own shape. Filled when it is on.
pub fn glyph(p: &Painter, t: &Theme, center: eframe::egui::Pos2, s: &Setup, internal: bool, accent: bool) {
    let (w, h) = logical_size(s.mode, 1.0, s.transform);
    let k = 30.0 / (w.max(h).max(1) as f32);
    let r = Rect::from_center_size(center, vec2(w as f32 * k, h as f32 * k).max(vec2(10.0, 10.0)));
    let c = if accent { t.iris } else if s.on { t.subtle } else { t.muted };
    if s.on {
        p.rect(r, CornerRadius::same(3), Theme::tint(c, 0.22), Stroke::new(1.5, c), StrokeKind::Inside);
    } else {
        p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.2, c), StrokeKind::Inside);
    }
    if internal {
        p.hline(r.x_range().expand(3.0), r.max.y + 3.0, Stroke::new(1.5, c));
    }
}

#[allow(clippy::too_many_arguments)]
fn screen_row(ui: &mut Ui, t: &Theme, m: &Monitor, s: &Setup, selected: bool, changed: bool, last_on: bool, acts: &mut Vec<Act>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter().clone();
    if selected {
        p.rect_filled(r, CornerRadius::same(8), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(8), t.overlay);
    }
    glyph(&p, t, pos2(r.min.x + 26.0, r.center().y), s, m.internal(), selected);
    let x = r.min.x + 52.0;
    let text_w = r.width() - 52.0 - 64.0;
    let name = clipped(ui, pos2(x, r.center().y - 9.0), &m.label(), W::SemiBold, 13.0, t.text, text_w);
    let mut sub = vec![m.name.clone()];
    if let Some(d) = m.diagonal_in() {
        sub.push(format!("{d:.0}\""));
    }
    sub.push(match (&s.mirror, s.on) {
        (_, false) => "Off".into(),
        (Some(target), true) => format!("Mirrors {target}"),
        (None, true) => format!("{}x{} @ {} Hz", s.mode.w, s.mode.h, hz_label(s.mode.hz)),
    });
    clipped(ui, pos2(x, r.center().y + 10.0), &sub.join(" · "), W::Medium, 11.5, t.muted, text_w);
    if changed {
        p.circle_filled(pos2(name.max.x + 9.0, name.center().y), 3.0, t.gold);
    }
    let sw = Rect::from_min_size(pos2(r.max.x - 46.0, r.center().y - 10.0), vec2(34.0, 20.0));
    let tip = if last_on { "One screen must stay on" } else if s.on { "Turn off (Ctrl+D)" } else { "Turn on (Ctrl+D)" };
    let mut child = ui.new_child(UiBuilder::new().max_rect(sw));
    let toggled = parts::switch(&mut child, t, s.on, !last_on).on_hover_text(tip).clicked();
    if toggled {
        acts.push(Act::Toggle(m.name.clone()));
    } else if resp.clicked() {
        acts.push(Act::Select(m.name.clone()));
    }
}

fn port_row(ui: &mut Ui, t: &Theme, name: &str, kind: &str, connected: bool, m: Option<&Monitor>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    let mid = r.center().y;
    let dot = if connected { t.foam } else { t.hl_high };
    p.circle_filled(pos2(r.min.x + 12.0, mid), 3.5, dot);
    let n = parts::text(p, pos2(r.min.x + 26.0, mid), Align2::LEFT_CENTER, name, W::MonoMedium, 12.0, t.text);
    let k = parts::text(p, pos2(n.max.x + 8.0, mid), Align2::LEFT_CENTER, kind, W::Medium, 11.5, t.muted);
    let (label, c) = match (connected, m) {
        (true, Some(m)) => (m.label(), t.subtle),
        (true, None) => ("Plugged in".into(), t.subtle),
        (false, _) => ("Empty".into(), t.muted),
    };
    let label = layout::cut(p, &label, W::Medium, 12.0, c, r.max.x - 20.0 - k.max.x);
    p.galley(Align2::RIGHT_CENTER.anchor_size(pos2(r.max.x - 8.0, mid), label.size()).min, label, c);
}

fn remembered_row(ui: &mut Ui, t: &Theme, r: &Remembered, enabled: bool, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let p = ui.painter().clone();
    parts::icon(&p, pos2(row.min.x + 14.0, row.center().y), Icon::Monitor, 15.0, t.muted);
    let x = row.min.x + 34.0;
    let w = row.width() - 34.0 - 44.0;
    clipped(ui, pos2(x, row.center().y - 8.0), &r.label(), W::Medium, 12.5, t.subtle, w);
    let sub = if r.disabled {
        "Kept off".to_string()
    } else {
        let mode = r.mode.map(|m| format!("{}x{} @ {} Hz", m.w, m.h, hz_label(m.hz))).unwrap_or_else(|| "Preferred mode".into());
        match &r.position {
            Some(pos) => format!("{mode} · at {}", pos.replace('x', ", ")),
            None => mode,
        }
    };
    clipped(ui, pos2(x, row.center().y + 9.0), &sub, W::Mono, 11.0, t.muted, w);
    let b = Rect::from_center_size(pos2(row.max.x - 20.0, row.center().y), vec2(29.0, 29.0));
    if enabled {
        let resp = parts::icon_button(&mut ui.new_child(UiBuilder::new().max_rect(b)), t, Icon::Trash, false);
        if resp.on_hover_text("Forget this screen's layout").clicked() {
            acts.push(Act::Forget(r.clone()));
        }
    }
}
