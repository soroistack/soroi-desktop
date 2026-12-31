use chrono::{DateTime, Local, Utc};
use eframe::egui::{Align2, CursorIcon, Frame, Id, Margin, Rect, Sense, Ui, pos2, vec2};

use super::{note, section_head, wrapped};
use crate::app::App;
use crate::model::{Item, Run};
use crate::theme::parts;
use crate::theme::{Theme, W, motion};

const RUNS: usize = 5;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        return note(ui, t, "Loading");
    };
    if state.runs.is_empty() && state.decided.is_empty() {
        ui.add_space(20.0);
        return note(ui, t, "Nothing yet. Each run shows here with every step it takes.");
    }
    for (i, r) in state.runs.iter().take(RUNS).enumerate() {
        run(ui, t, app, r, i == 0);
    }
    if !state.decided.is_empty() {
        ui.add_space(14.0);
        section_head(ui, t, "Sent and skipped", None);
        for item in &state.decided {
            decided(ui, t, app, item);
        }
    }
}

fn when(at: DateTime<Utc>) -> String {
    let at = at.with_timezone(&Local);
    let days = (Local::now().date_naive() - at.date_naive()).num_days();
    match days {
        0 => at.format("%H:%M").to_string(),
        1 => at.format("yesterday %H:%M").to_string(),
        _ => at.format("%-d %b").to_string(),
    }
}

fn run(ui: &mut Ui, t: &Theme, app: &mut App, r: &Run, newest: bool) {
    let open = app.open_run.as_ref().map_or(newest, |id| *id == r.id);
    let color = app.brand_color(t, &r.brand);
    let state = match r.state.as_str() {
        "running" => "is looking now".to_string(),
        "failed" => "failed".into(),
        "done" if r.items == 1 => "found 1 thread".into(),
        "done" if r.items > 1 => format!("found {} threads", r.items),
        "done" => "found nothing new".into(),
        _ => "was stopped".into(),
    };
    let shown =
        Frame::NONE.fill(Theme::tint(color, 0.13)).corner_radius(14).inner_margin(Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
            let p = ui.painter();
            let at = parts::text(
                p,
                rect.right_center(),
                Align2::RIGHT_CENTER,
                &when(r.started_at),
                W::Medium,
                12.5,
                t.subtle,
            );
            let bright = t.readable(color, t.surface);
            let name = parts::line(p, rect.left_center(), &r.brand, W::Bold, 15.0, bright, rect.width() * 0.5);
            let tint = if r.state == "failed" { t.readable(t.love, t.surface) } else { t.text };
            let from = name.right_center() + vec2(6.0, 0.0);
            parts::line(p, from, &state, W::SemiBold, 15.0, tint, at.min.x - from.x - 8.0);
            if !r.summary.is_empty() {
                wrapped(ui, &r.summary, W::Regular, 13.5, t.subtle);
            }
            if open && !r.steps.is_empty() {
                ui.add_space(4.0);
                for s in &r.steps {
                    ui.horizontal_top(|ui| {
                        let time = s.at.with_timezone(&Local).format("%H:%M").to_string();
                        let (at, _) = ui.allocate_exact_size(vec2(44.0, 18.0), Sense::hover());
                        parts::text(
                            ui.painter(),
                            at.left_center(),
                            Align2::LEFT_CENTER,
                            &time,
                            W::Medium,
                            12.5,
                            t.muted,
                        );
                        wrapped(ui, &s.text, W::Regular, 13.0, t.text);
                    });
                }
            }
        });
    let resp = ui.interact(shown.response.rect, Id::unique(("run", &r.id)), Sense::click());
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.open_run = Some(if open { String::new() } else { r.id.clone() });
    }
}

fn decided(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect.expand2(vec2(8.0, 0.0)), 12.0, t.surface.gamma_multiply(hover));
    let sent = item.status == "sent";
    let color = app.brand_color(t, &item.brand);
    let tile = Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(36.0, 36.0));
    let (fill, ink) = if sent { (color, parts::ink(color)) } else { (t.surface, t.muted) };
    p.rect_filled(tile, 10.0, fill);
    crate::icon::network(p, &item.network, tile.center(), 17.0, ink);
    let left = pos2(tile.max.x + 12.0, rect.center().y);
    let width = rect.max.x - left.x;
    let name = if sent { t.text } else { t.subtle };
    parts::line(p, left - vec2(0.0, 9.0), &item.title, W::SemiBold, 13.5, name, width);
    let at = item.decided_at.map(when).unwrap_or_default();
    let detail = if sent { format!("Sent as {}, {at}", item.handle) } else { format!("Skipped {at}") };
    parts::line(p, left + vec2(0.0, 9.0), &detail, W::Medium, 12.5, t.subtle, width);
    if resp.clicked() {
        app.open_item(item);
    }
}
