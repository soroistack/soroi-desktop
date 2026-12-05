use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Id, Painter, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use crate::app::{App, SEARCH_ID};
use crate::format;
use crate::store::Summary;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 76.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    toolbar(ui, t, app);
    ui.add_space(10.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let body = rect.shrink2(vec2(0.0, 6.0));
    if !app.loaded {
        return;
    }
    let rows: Vec<Summary> = app.visible().into_iter().cloned().collect();
    if rows.is_empty() {
        empty(&p, t, body, app);
        return;
    }
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let now = format::now_ms();
    let (mut pick, mut open) = (None, false);
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("mails").auto_shrink([false, false]).show(ui, |ui| {
            for s in &rows {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = selected.as_deref() == Some(s.id.as_str());
                if on && scroll_to {
                    resp.scroll_to_me(None);
                    scroll_to = false;
                }
                if ui.is_rect_visible(r) {
                    paint_row(ui.painter(), t, r, s, on, resp.hovered(), now);
                }
                if resp.clicked() {
                    pick = Some(s.id.clone());
                }
                open |= resp.double_clicked();
            }
        });
    });
    if let Some(id) = pick {
        app.select(&id);
    }
    if open {
        app.open_in_browser();
    }
}

fn empty(p: &Painter, t: &Theme, body: Rect, app: &App) {
    let c = body.center();
    let (head, sub) = if !app.search.trim().is_empty() {
        (format!("Nothing matches \u{201c}{}\u{201d}", app.search.trim()), "Press Esc to clear the search".to_string())
    } else {
        ("No mail yet".into(), format!("Mail sent to {} shows here", app.settings.smtp))
    };
    parts::icon(p, c - vec2(0.0, 34.0), Icon::Envelope, 28.0, t.muted);
    parts::text(p, c, Align2::CENTER_CENTER, &head, W::SemiBold, 14.0, t.subtle);
    parts::text(p, c + vec2(0.0, 22.0), Align2::CENTER_CENTER, &sub, W::Medium, 12.0, t.muted);
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (search, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.search, "Search, or to: from: subject: is:unread", Icon::Search);
    if app.focus_search {
        resp.request_focus();
        app.focus_search = false;
    }
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let slot = Rect::from_center_size(pos2(search.max.x - 19.0, search.center().y), vec2(22.0, 22.0));
    if !app.search.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            app.search.clear();
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
}

fn line(
    p: &Painter,
    s: &str,
    w: W,
    size: f32,
    c: eframe::egui::Color32,
    room: f32,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job =
        LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(room.max(30.0));
    p.layout_job(job)
}

fn paint_row(p: &Painter, t: &Theme, r: Rect, s: &Summary, on: bool, hover: bool, now: i64) {
    let fill = r.shrink2(vec2(6.0, 2.0));
    if on {
        p.rect_filled(fill, CornerRadius::same(8), Theme::tint(t.iris, 0.16));
    } else if hover {
        p.rect_filled(fill, CornerRadius::same(8), t.overlay);
    }
    let x = r.min.x + 30.0;
    let rx = r.max.x - 20.0;
    let top = r.min.y + 20.0;
    if !s.read {
        p.circle_filled(pos2(r.min.x + 17.0, top), 4.0, t.iris);
    }
    let when = format::short_time(s.received, now);
    let wr = parts::text(p, pos2(rx, top), Align2::RIGHT_CENTER, &when, W::Medium, 11.5, t.muted);
    let mut right = wr.min.x - 10.0;
    if s.attachments > 0 {
        parts::icon(p, pos2(right - 7.0, top), Icon::Clip, 13.0, t.subtle);
        right -= 22.0;
    }
    let who_c = if on { t.iris } else { t.text };
    let who = line(p, s.from.label(), if s.read { W::Medium } else { W::SemiBold }, 13.0, who_c, right - x - 6.0);
    p.galley(pos2(x, top - who.size().y / 2.0), who, who_c);
    let subject = if s.subject.is_empty() { "(no subject)" } else { s.subject.as_str() };
    let sc = if s.read { t.subtle } else { t.text };
    let g = line(p, subject, if s.read { W::Medium } else { W::SemiBold }, 12.5, sc, rx - x);
    p.galley(pos2(x, top + 19.0 - g.size().y / 2.0), g, sc);
    let g = line(p, &s.snippet, W::Medium, 12.0, t.muted, rx - x);
    p.galley(pos2(x, top + 37.0 - g.size().y / 2.0), g, t.muted);
}
