use eframe::egui::{Align2, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::{card, chips, info_row, label, note, row};
use crate::app::App;
use crate::model::{Limit, LimitRange};
use crate::sys::battery::Battery;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

const PRESETS: [u8; 3] = [60, 80, 90];

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(snap) = app.snap.clone() else { return };
    let Some(b) = snap.battery.clone() else {
        card(ui, t, Icon::Battery, "Battery", "No battery found", |ui| note(ui, t, "This machine runs on mains power only.", None));
        return;
    };
    let sub = if b.model.is_empty() { b.name.clone() } else { b.model.clone() };
    card(ui, t, Icon::Battery, "Battery", &sub, |ui| {
        charge(ui, t, &b, app.draft.limit, snap.on_ac);
        ui.add_space(10.0);
        if let Some(h) = b.health {
            let detail = b.capacity.map(|(f, d, u)| format!(" · {f:.1} of {d:.1} {u}")).unwrap_or_default();
            let c = (h < 0.7).then_some(t.gold);
            info_row(ui, t, "Health", &format!("{:.0}%{detail}", h * 100.0), c);
        }
        if let Some(c) = b.cycles {
            info_row(ui, t, "Charge cycles", &c.to_string(), None);
        }
        if let Some((_, mode)) = &b.charge_types {
            info_row(ui, t, "Firmware mode", mode, None);
        }
        limit(ui, t, app, &b, snap.tlp.installed);
    });
}

/// The big percentage and a meter with the limit marked on it.
fn charge(ui: &mut Ui, t: &Theme, b: &Battery, limit: Option<Limit>, on_ac: Option<bool>) {
    let p = ui.painter().clone();
    let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let n = parts::text(&p, pos2(top.min.x, top.center().y), Align2::LEFT_CENTER, &format!("{}%", b.percent), W::Bold, 34.0, t.text);
    let mut state = match (b.status.as_str(), on_ac) {
        ("Not charging", _) if limit.is_some_and(|l| b.percent >= l.start) => "Held at the limit".to_string(),
        ("Not charging", _) => "Plugged in, not charging".to_string(),
        (s, _) => s.to_string(),
    };
    if let Some(w) = b.power_w {
        state += &format!(" · {w:.1} W");
    }
    parts::text(&p, pos2(n.max.x + 14.0, n.center().y + 4.0), Align2::LEFT_CENTER, &state, W::Medium, 13.0, t.subtle);

    ui.add_space(6.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let track = Rect::from_min_size(pos2(bar.min.x, bar.max.y - 10.0), vec2(bar.width(), 10.0));
    p.rect_filled(track, CornerRadius::same(5), t.hl_low.lerp_to_gamma(t.overlay, 0.4));
    let fill_c = match b.percent {
        0..=10 => t.love,
        11..=20 => t.gold,
        _ if on_ac == Some(true) => t.foam,
        _ => t.iris,
    };
    let w = track.width() * b.percent as f32 / 100.0;
    p.rect_filled(Rect::from_min_size(track.min, vec2(w.max(10.0), track.height())), CornerRadius::same(5), fill_c);
    if let Some(l) = limit {
        let x = track.min.x + track.width() * l.stop as f32 / 100.0;
        p.vline(x, track.min.y - 4.0..=track.max.y + 2.0, Stroke::new(2.0, t.text));
        parts::text(&p, pos2(x, track.min.y - 6.0), Align2::RIGHT_BOTTOM, &format!("stops at {}%", l.stop), W::Medium, 11.0, t.subtle);
        if l.start > 0 {
            let x = track.min.x + track.width() * l.start as f32 / 100.0;
            p.vline(x, track.min.y..=track.max.y, Stroke::new(1.0, t.text.gamma_multiply(0.5)));
        }
    }
}

fn limit(ui: &mut Ui, t: &Theme, app: &mut App, b: &Battery, tlp: bool) {
    label(ui, t, "Charge limit", Some("Stopping early keeps the battery healthy"));
    let Some(range) = b.range else {
        let text = if cfg!(target_os = "macos") {
            "macOS manages the charge itself. Turn on Optimized Charging in System Settings > Battery."
        } else {
            "This battery has no charge limit control."
        };
        note(ui, t, text, None);
        return;
    };
    if !tlp {
        note(ui, t, "Install TLP to set a charge limit.", Some(t.gold));
        return;
    }
    let current = app.draft.limit;
    let custom = current.is_some_and(|l| !PRESETS.iter().any(|&s| range.preset(s) == l));
    let mut labels = vec![("No limit".to_string(), current.is_none())];
    labels.extend(PRESETS.iter().map(|&s| (format!("{s}%"), current == Some(range.preset(s)))));
    if custom {
        labels.push(("Custom".to_string(), true));
    }
    match chips(ui, t, &labels, app.busy.is_none()) {
        Some(0) => app.draft.limit = None,
        Some(i) if i <= PRESETS.len() => app.draft.limit = Some(range.preset(PRESETS[i - 1])),
        _ => {}
    }
    ui.add_space(6.0);
    if let Some(l) = app.draft.limit {
        let live = app.live().and_then(|c| c.limit);
        stepper_row(ui, t, app, range, "Stop charging at", l, live.map(|v| v.stop) != Some(l.stop), |l, d| Limit { stop: l.stop.saturating_add_signed(d * 5), ..l });
        if range.has_start {
            stepper_row(ui, t, app, range, "Start again below", l, live.map(|v| v.start) != Some(l.start), |l, d| Limit { start: l.start.saturating_add_signed(d * 5), ..l });
        }
    }
    if b.charge_types.as_ref().is_some_and(|(_, m)| m != "Custom") && app.draft.limit.is_some() {
        note(ui, t, "Apply switches the firmware to its Custom mode, which uses the limit.", None);
    }
    let live_limit = app.live().and_then(|c| c.limit);
    if live_limit.is_some() && app.draft.limit == live_limit {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Charge to 100% once", Btn::Secondary, Some(Icon::Bolt), None).on_hover_text("Until the next boot or Apply").clicked() {
                app.full_charge(ui.ctx());
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn stepper_row(ui: &mut Ui, t: &Theme, app: &mut App, range: LimitRange, name: &str, l: Limit, changed: bool, step: impl Fn(Limit, i8) -> Limit) {
    let value = if name.starts_with("Stop") { l.stop } else { l.start };
    let up = range.fit(step(l, 1));
    let down = range.fit(step(l, -1));
    let dir = row(ui, t, name, |ui| parts::stepper(ui, t, &format!("{value}%"), down != l, up != l, changed, 132.0));
    if dir != 0 && app.busy.is_none() {
        app.draft.limit = Some(if dir > 0 { up } else { down });
    }
}
