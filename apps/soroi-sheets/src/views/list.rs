use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};
use crate::views::when;

const WIDTH: f32 = 760.0;
const ROW_H: f32 = 48.0;

/// Every workbook on this computer, the last changed first.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let w = WIDTH.min(full.width() - 48.0);
    let x = full.center().x - w / 2.0;
    let p = ui.painter().clone();
    let head = Rect::from_min_size(pos2(x, full.min.y + 36.0), vec2(w, 56.0));
    parts::text(&p, head.left_top(), Align2::LEFT_TOP, "Sheets", W::SemiBold, 26.0, t.text);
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
            new = parts::button(ui, t, "New sheet", Btn::Primary, Some(Icon::Plus), Some(&parts::key_hint("Ctrl+N"))).clicked();
            import = parts::button(ui, t, "Open file", Btn::Secondary, Some(Icon::Import), Some(&parts::key_hint("Ctrl+O"))).clicked();
        });
    });
    if new {
        app.new_book();
        return;
    }
    if import {
        app.pick_file(&ctx);
    }
    let list = Rect::from_min_max(pos2(x, head.max.y + 24.0), pos2(x + w, full.max.y - 24.0));
    if app.books.is_empty() {
        let r = Rect::from_min_size(list.min, vec2(w, 180.0));
        p.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
        parts::icon(&p, r.center() - vec2(0.0, 30.0), Icon::Grid, 26.0, t.muted);
        parts::text(&p, r.center() + vec2(0.0, 6.0), Align2::CENTER_CENTER, "No sheets yet.", W::SemiBold, 14.0, t.text);
        parts::text(&p, r.center() + vec2(0.0, 28.0), Align2::CENTER_CENTER, "Make a new one, or open or drop an .xlsx, .ods or .csv file.", W::Regular, 13.0, t.subtle);
        return;
    }
    let mut open = None;
    let mut reveal = None;
    let has_files = !app.demo;
    let reveal_tip = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Files" };
    let mut delete = None;
    let mut ask = None;
    let mut cancel = false;
    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(list), |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let n = app.books.len();
            let (frame, _) = ui.allocate_exact_size(vec2(w, ROW_H * n as f32), Sense::hover());
            let p = ui.painter().clone();
            p.rect(frame, CornerRadius::same(12), t.surface, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
            for (i, wb) in app.books.iter().enumerate() {
                let row = Rect::from_min_size(frame.min + vec2(0.0, ROW_H * i as f32), vec2(w, ROW_H));
                if i > 0 {
                    p.line_segment([row.left_top(), row.right_top()], Stroke::new(1.0, t.hl_low));
                }
                let bin = Rect::from_center_size(pos2(row.max.x - 30.0, row.center().y), vec2(29.0, 29.0));
                let confirming = app.confirm_delete.as_deref() == Some(wb.id.as_str());
                let bin = if confirming { Rect::from_min_max(pos2(bin.max.x - 86.0, bin.min.y), bin.max) } else { bin };
                let folder = Rect::from_center_size(pos2(bin.min.x - 20.0, row.center().y), vec2(29.0, 29.0));
                let main = Rect::from_min_max(row.min, pos2(folder.min.x - 6.0, row.max.y));
                let resp = ui.interact(main, Id::unique(("book", &wb.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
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
                parts::icon(&p, pos2(row.min.x + 26.0, row.center().y), Icon::Grid, 16.0, t.iris);
                let time = parts::text(&p, pos2(folder.min.x - 14.0, row.center().y), Align2::RIGHT_CENTER, &when(wb.updated), W::Medium, 12.0, t.muted);
                let unsynced = wb.sync.base.is_none() && app.account.is_some();
                let room = time.min.x - row.min.x - 58.0 - if unsynced { 120.0 } else { 0.0 };
                let title = layout::cut(&p, &wb.title, W::Medium, 14.0, t.text, room);
                let at = Align2::LEFT_CENTER.anchor_size(pos2(row.min.x + 46.0, row.center().y), title.size());
                p.galley(at.min, title, t.text);
                if unsynced {
                    parts::tag(&p, t, pos2(at.max.x + 10.0, row.center().y), "Not synced yet", t.gold, false);
                }
                if has_files {
                    let f = ui.interact(folder, Id::unique(("reveal", &wb.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if f.hovered() {
                        p.rect_filled(folder, CornerRadius::same(8), t.overlay);
                    }
                    parts::icon(&p, folder.center(), Icon::Folder, 15.0, if f.hovered() { t.text } else { t.muted });
                    if f.on_hover_text(reveal_tip).clicked() {
                        reveal = Some(wb.id.clone());
                    }
                }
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
                    if b.on_hover_text("Delete this sheet").clicked() {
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
        app.delete_book(&id);
    }
    if let Some(id) = open {
        app.open(&id);
    }
    if let Some(id) = reveal {
        app.reveal_book(&id);
    }
}
