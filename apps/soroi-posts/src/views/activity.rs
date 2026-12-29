//! What Claude did: the latest runs with their steps, and the texts that were sent or skipped.

use chrono::{DateTime, Local, Utc};
use eframe::egui::{CursorIcon, Id, Margin, Sense, Ui, vec2};

use super::{card, note, section_head, wrapped};
use crate::app::App;
use crate::model::{Item, Run, network_name};
use crate::theme::parts::{self};
use crate::theme::{Theme, W};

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
        ui.add_space(8.0);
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
    let (label, color) = match r.state.as_str() {
        "running" => ("Looking for threads", t.iris),
        "done" => ("Done", t.foam),
        "failed" => ("Failed", t.love),
        _ => ("Stopped", t.gold),
    };
    let shown = card(t).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let p = ui.painter();
        let color = t.readable(color, t.surface);
        let name =
            parts::text(p, rect.left_center(), eframe::egui::Align2::LEFT_CENTER, label, W::SemiBold, 13.0, color);
        let found = if r.items == 1 { "1 found".into() } else { format!("{} found", r.items) };
        let detail = format!("{}, {found}", when(r.started_at));
        parts::line(
            p,
            name.right_center() + vec2(9.0, 0.0),
            &detail,
            W::Medium,
            12.0,
            t.muted,
            rect.max.x - name.max.x - 10.0,
        );
        if !r.summary.is_empty() {
            wrapped(ui, &r.summary, W::Regular, 12.5, t.subtle);
        }
        if open {
            for s in &r.steps {
                ui.horizontal_top(|ui| {
                    let time = s.at.with_timezone(&Local).format("%H:%M").to_string();
                    let (at, _) = ui.allocate_exact_size(vec2(40.0, 17.0), Sense::hover());
                    parts::text(
                        ui.painter(),
                        at.left_center(),
                        eframe::egui::Align2::LEFT_CENTER,
                        &time,
                        W::Mono,
                        11.0,
                        t.muted,
                    );
                    wrapped(ui, &s.text, W::Regular, 12.5, t.text);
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
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let url = item.sent_url.as_ref().or(item.url.as_ref());
    if resp.hovered() && url.is_some() {
        ui.painter().rect_filled(rect.expand2(vec2(8.0, 0.0)), 8.0, t.surface);
    }
    let p = ui.painter();
    let left = rect.left_center();
    parts::line(p, left - vec2(0.0, 9.0), &item.title, W::Medium, 13.0, t.text, rect.width());
    let at = item.decided_at.map(when).unwrap_or_default();
    let detail = format!("{}, {} {at}", network_name(&item.network), item.status);
    parts::line(p, left + vec2(0.0, 9.0), &detail, W::Medium, 11.5, t.muted, rect.width());
    if let Some(url) = url
        && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    {
        app.open_page(url);
    }
}
