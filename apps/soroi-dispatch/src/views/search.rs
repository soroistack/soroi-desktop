//! Search: a field and the tasks that hold its words, archived ones too.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Sense, Ui, epaint::text::LayoutJob, pos2, text::TextFormat,
    text::TextWrapping, vec2,
};

use super::{modal, state_color};
use crate::app::App;
use crate::format;
use crate::search::{self, Place};
use crate::theme::parts;
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 54.0;
const ROWS: usize = 8;

pub fn field_id() -> Id {
    Id::unique("dispatch-search")
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let mut open = None;
    modal::show(ctx, t, "search", 680.0, |ui| {
        let Some(f) = &mut app.search else { return };
        modal::heading(ui, t, "Search tasks", "");
        let focus = std::mem::take(&mut f.focus);
        modal::line(ui, t, field_id(), &mut f.query, "Words from the title, ticket, folder or chat", false, focus);
        app.refresh_search();
        ui.add_space(10.0);
        open = rows(ui, t, app);
        let Some(f) = &app.search else { return };
        let n = f.hits.len();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let p = ui.painter().with_clip_rect(r);
        let keys = [("Up Down", "Choose"), ("Enter", "Open"), ("Esc", "Close")];
        parts::hints(&p, t, r.left_center() + vec2(0.0, 4.0), &keys);
        if n > 0 {
            let count = format!("{} of {}", f.row + 1, n);
            parts::text(&p, r.right_center() + vec2(0.0, 4.0), Align2::RIGHT_CENTER, &count, W::Medium, 11.0, t.muted);
        }
    });
    if let Some(id) = open {
        app.open_hit(id);
    }
}

/// The hits around the selected one. Returns a clicked task.
fn rows(ui: &mut Ui, t: &Theme, app: &App) -> Option<u64> {
    let f = app.search.as_ref()?;
    let w = ui.available_width();
    if f.hits.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
        let note = if f.query.trim().is_empty() { "No tasks yet" } else { "No task has all these words" };
        parts::text(
            ui.painter(),
            r.left_center() + vec2(10.0, 0.0),
            Align2::LEFT_CENTER,
            note,
            W::Medium,
            13.0,
            t.muted,
        );
        return None;
    }
    let words = search::words(&f.query);
    let now = format::now();
    let n = f.hits.len();
    let first = f.row.saturating_sub(ROWS - 1).min(n.saturating_sub(ROWS));
    let mut clicked = None;
    for (i, h) in f.hits.iter().enumerate().skip(first).take(ROWS) {
        let Some(task) = app.task(h.id) else { continue };
        let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::CLICK);
        let on = i == f.row;
        let fill = if on {
            Theme::tint(t.iris, 0.22)
        } else if resp.hovered() {
            Theme::tint(t.iris, 0.08)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, CornerRadius::same(8), fill);
        if resp.clicked() {
            clicked = Some(h.id);
        }
        let p = ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0)));
        let top = r.min.y + 17.0;
        let mut right = r.max.x - 12.0;
        let age = format::ago(task.updated, now);
        right = parts::text(&p, pos2(right, top), Align2::RIGHT_CENTER, &age, W::Medium, 11.0, t.muted).min.x - 10.0;
        let (place, pc) = if h.archived {
            ("Archived".to_string(), t.subtle)
        } else {
            (task.column.label().to_string(), t.readable(state_color(t, task), t.overlay))
        };
        right = parts::text(&p, pos2(right, top), Align2::RIGHT_CENTER, &place, W::SemiBold, 11.0, pc).min.x - 12.0;
        let dot = if h.archived { t.muted } else { state_color(t, task) };
        p.circle_filled(pos2(r.min.x + 16.0, top), 3.5, dot);
        let x = r.min.x + 28.0;
        let title = marked(&p, t, &task.title, &words, W::SemiBold, 14.0, t.text, right - x);
        p.galley(pos2(x, top - title.size().y / 2.0), title, t.text);
        let line = if h.snippet.is_empty() { task.status.clone() } else { format!("{}{}", label(h.place), h.snippet) };
        let g = marked(&p, t, &line, &words, W::Medium, 12.0, t.subtle, r.max.x - 12.0 - x);
        p.galley(pos2(x, r.min.y + 30.0), g, t.subtle);
    }
    clicked
}

fn label(p: Place) -> &'static str {
    match p {
        Place::Title => "Title: ",
        Place::Ticket => "Ticket: ",
        Place::Folder => "Folder: ",
        Place::Prompt => "First message: ",
        Place::Chat => "Chat: ",
    }
}

/// One line of `s` cut with "…", with the query's words on a gold tint.
#[allow(clippy::too_many_arguments)]
fn marked(
    p: &egui::Painter,
    t: &Theme,
    s: &str,
    words: &[String],
    w: W,
    size: f32,
    c: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let s = format::line(s, 400);
    let plain = TextFormat { font_id: font(w, size), color: c, ..Default::default() };
    let hi = TextFormat { background: Theme::tint(t.gold, 0.35), color: t.text, ..plain.clone() };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for r in search::marks(&s, words) {
        job.append(&s[at..r.start], 0.0, plain.clone());
        job.append(&s[r.clone()], 0.0, hi.clone());
        at = r.end;
    }
    job.append(&s[at..], 0.0, plain);
    job.wrap = TextWrapping {
        max_width: width.max(10.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    p.layout_job(job)
}
