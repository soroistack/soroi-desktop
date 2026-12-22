use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views::when;

const WIDTH: f32 = 760.0;
const ROW_H: f32 = 58.0;

/// Every document on this computer, the last changed first, with a search over titles and text.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let w = WIDTH.min(full.width() - 48.0);
    let x = full.center().x - w / 2.0;
    let p = ui.painter().clone();
    let head = Rect::from_min_size(pos2(x, full.min.y + 36.0), vec2(w, 56.0));
    parts::text(&p, head.left_top(), Align2::LEFT_TOP, "Documents", W::SemiBold, 26.0, t.text);
    let sub = match &app.account {
        Some(a) if !a.workspace.is_empty() => format!("Saved on this computer and synced with {}.", a.workspace),
        _ => "Saved on this computer. Connect Soroi in Settings to use them on the web too.".to_string(),
    };
    let sub = p.layout(sub, font(W::Regular, 13.0), t.subtle, w);
    let head = head.with_max_y(head.max.y + sub.size().y - sub.rows[0].height());
    p.galley(head.left_top() + vec2(0.0, 38.0), sub, t.subtle);
    let mut new = false;
    let mut import = false;
    let ctx = ui.ctx().clone();
    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(head.max.x - 300.0, head.min.y + 4.0), pos2(head.max.x, head.min.y + 36.0))), |ui| {
        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            new = parts::button(ui, t, "New document", Btn::Primary, Some(Icon::Plus), Some(&parts::key_hint("Ctrl+N"))).clicked();
            import = parts::button(ui, t, "Open file", Btn::Secondary, Some(Icon::Import), None).clicked();
        });
    });
    if new {
        app.new_doc();
        return;
    }
    if import {
        app.pick_file(&ctx);
    }
    let search = Rect::from_min_size(pos2(x, head.max.y + 16.0), vec2(w, 36.0));
    p.rect_filled(search, CornerRadius::same(8), t.surface);
    parts::icon(&p, pos2(search.min.x + 18.0, search.center().y), Icon::Search, 14.0, t.muted);
    ui.put(
        Rect::from_min_max(pos2(search.min.x + 34.0, search.min.y), search.max - vec2(12.0, 0.0)),
        TextEdit::singleline(&mut app.query)
            .id(Id::unique("search"))
            .frame(eframe::egui::Frame::NONE)
            .hint_text("Search documents")
            .font(font(W::Medium, 13.5))
            .text_color(t.text)
            .align(eframe::egui::Align2::LEFT_CENTER)
            .desired_width(f32::INFINITY),
    );
    let q = app.query.trim().to_lowercase();
    let shown: Vec<usize> = (0..app.docs.len())
        .filter(|&i| q.is_empty() || app.docs[i].title.to_lowercase().contains(&q) || app.docs[i].doc.plain_text().to_lowercase().contains(&q))
        .collect();
    let list = Rect::from_min_max(pos2(x, search.max.y + 16.0), pos2(x + w, full.max.y - 24.0));
    if shown.is_empty() && !q.is_empty() {
        parts::text(&p, list.center_top() + vec2(0.0, 40.0), Align2::CENTER_CENTER, "No document has these words.", W::Medium, 13.5, t.subtle);
        return;
    }
    if app.docs.is_empty() {
        let r = Rect::from_min_size(list.min, vec2(w, 180.0));
        p.rect_filled(r, CornerRadius::same(12), t.surface);
        parts::icon(&p, r.center() - vec2(0.0, 30.0), Icon::Doc, 26.0, t.muted);
        parts::text(&p, r.center() + vec2(0.0, 6.0), Align2::CENTER_CENTER, "No documents yet.", W::SemiBold, 14.0, t.text);
        parts::text(&p, r.center() + vec2(0.0, 28.0), Align2::CENTER_CENTER, "Make a new one, or open or drop a Word file.", W::Regular, 13.0, t.subtle);
        return;
    }
    let mut open = None;
    let mut delete = None;
    let mut ask = None;
    let mut cancel = false;
    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(list), |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let n = shown.len();
            let (frame, _) = ui.allocate_exact_size(vec2(w, ROW_H * n as f32), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(frame, CornerRadius::same(12), t.surface);
            for (i, wb) in shown.iter().map(|&k| &app.docs[k]).enumerate() {
                let row = Rect::from_min_size(frame.min + vec2(0.0, ROW_H * i as f32), vec2(w, ROW_H));
                if i > 0 {
                    p.line_segment([row.left_top(), row.right_top()], Stroke::new(1.0, t.hl_low));
                }
                let bin = Rect::from_center_size(pos2(row.max.x - 30.0, row.center().y), vec2(29.0, 29.0));
                let confirming = app.confirm_delete.as_deref() == Some(wb.id.as_str());
                let bin = if confirming { Rect::from_min_max(pos2(bin.max.x - 86.0, bin.min.y), bin.max) } else { bin };
                let main = Rect::from_min_max(row.min, pos2(bin.min.x - 6.0, row.max.y));
                let resp = ui.interact(main, Id::unique(("doc", &wb.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    let round = CornerRadius {
                        nw: if i == 0 { 12 } else { 0 },
                        sw: if i == n - 1 { 12 } else { 0 },
                        ne: 0,
                        se: 0,
                    };
                    p.rect_filled(main.shrink(1.0), round, t.overlay);
                }
                if resp.clicked() {
                    open = Some(wb.id.clone());
                }
                parts::icon(&p, pos2(row.min.x + 26.0, row.center().y), Icon::Doc, 16.0, t.iris);
                let unsynced = wb.sync.base.is_none() && app.account.is_some();
                let title = parts::fit(&p, &wb.shown_title(), W::Medium, 14.0, main.max.x - row.min.x - 126.0 - if unsynced { 120.0 } else { 0.0 });
                let title = parts::text(&p, pos2(row.min.x + 46.0, row.center().y - 9.0), Align2::LEFT_CENTER, &title, W::Medium, 14.0, if wb.title.trim().is_empty() { t.subtle } else { t.text });
                let excerpt = wb.excerpt();
                let room = (main.max.x - row.min.x - 46.0 - 90.0).max(40.0);
                let excerpt = parts::fit(&p, if excerpt.is_empty() { "Empty" } else { &excerpt }, W::Regular, 12.5, room);
                parts::text(&p, pos2(row.min.x + 46.0, row.center().y + 10.0), Align2::LEFT_CENTER, &excerpt, W::Regular, 12.5, t.muted);
                if unsynced {
                    parts::tag(&p, t, pos2(title.max.x + 10.0, title.center().y), "Not synced yet", t.gold, false);
                }
                parts::text(&p, pos2(bin.min.x - 14.0, row.center().y), Align2::RIGHT_CENTER, &when(wb.updated), W::Medium, 12.0, t.muted);
                let b = ui.interact(bin, Id::unique(("delete", &wb.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if confirming {
                    p.rect_filled(bin, CornerRadius::same(8), if b.hovered() { t.love } else { Theme::tint(t.love, 0.18) });
                    let c = if b.hovered() { t.on_accent(t.love) } else { t.readable(t.love, t.surface) };
                    parts::text(&p, bin.center(), Align2::CENTER_CENTER, "Delete?", W::SemiBold, 12.0, c);
                    if b.clicked() {
                        delete = Some(wb.id.clone());
                    }
                } else {
                    if b.hovered() {
                        p.rect_filled(bin, CornerRadius::same(8), t.overlay);
                    }
                    parts::icon(&p, bin.center(), Icon::Trash, 15.0, if b.hovered() { t.love } else { t.muted });
                    if b.on_hover_text("Delete this document").clicked() {
                        ask = Some(wb.id.clone());
                    }
                }
            }
            if ui.input(|i| i.pointer.any_pressed()) && ask.is_none() && delete.is_none() {
                cancel = true;
            }
        });
    });
    if cancel {
        app.confirm_delete = None;
    }
    if let Some(id) = ask {
        app.confirm_delete = Some(id);
    }
    if let Some(id) = delete {
        app.delete_doc(&id);
    }
    if let Some(id) = open {
        app.open(&id);
    }
}
