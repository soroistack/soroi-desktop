//! Search: a field at the top of the board. The board shows only the cards that hold its words.

use eframe::egui::{
    self, Align2, Color32, Id, Rect, Sense, Ui, UiBuilder, epaint::text::LayoutJob, text::TextFormat,
    text::TextWrapping, vec2,
};

use super::modal;
use crate::app::App;
use crate::format;
use crate::search::{self, Place};
use crate::theme::parts;
use crate::theme::{Theme, W, font};

const FIELD_H: f32 = 36.0;
/// Room for the count next to the field.
const COUNT_W: f32 = 220.0;

pub fn field_id() -> Id {
    Id::unique("dispatch-search")
}

pub fn bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(f) = &mut app.search else { return };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD_H), Sense::hover());
    let field = Rect::from_min_size(r.min, vec2((r.width() - COUNT_W).min(640.0), FIELD_H));
    ui.scope_builder(UiBuilder::new().max_rect(field), |ui| {
        modal::line(ui, t, field_id(), &mut f.query, "Words from the title, ticket, folder or chat", false, false);
    });
    app.refresh_search();
    let Some(hits) = app.hits() else { return };
    let count = if hits.is_empty() { "No task has all these words".into() } else { format::count(hits.len(), "task") };
    let at = field.right_center() + vec2(14.0, 0.0);
    parts::text(ui.painter(), at, Align2::LEFT_CENTER, &count, W::Medium, 12.0, t.muted);
}

pub fn label(p: Place) -> &'static str {
    match p {
        Place::Title => "Title: ",
        Place::Ticket => "Ticket: ",
        Place::Folder => "Folder: ",
        Place::Prompt => "First message: ",
        Place::Chat => "Chat: ",
    }
}

/// Up to `rows` lines of `s` cut with "…", with the query's words on a gold tint.
#[allow(clippy::too_many_arguments)]
pub fn marked(
    p: &egui::Painter,
    t: &Theme,
    s: &str,
    words: &[String],
    w: W,
    size: f32,
    c: Color32,
    width: f32,
    rows: usize,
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
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('\u{2026}'),
    };
    p.layout_job(job)
}
