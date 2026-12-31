use eframe::egui::{Align, Align2, CornerRadius, CursorIcon, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Ask};
use crate::files::Purpose;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};
use crate::util::{format_bytes, when};

const WIDTH: f32 = 760.0;
const ROW_H: f32 = 52.0;

enum Act {
    Open(String),
    Copy(String),
    Show(String),
    Delete(String),
    OpenFile(std::path::PathBuf),
    Pick,
}

/// The PDFs kept on this computer, the last changed first, and the files opened lately.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let w = WIDTH.min(full.width() - 48.0);
    let x = full.center().x - w / 2.0;
    let p = ui.painter().clone();
    let head = Rect::from_min_size(pos2(x, full.min.y + 36.0), vec2(w, 56.0));
    parts::text(&p, head.left_top(), Align2::LEFT_TOP, "PDFs", W::SemiBold, 26.0, t.text);
    let sub = match &app.account {
        Some(a) if !a.workspace.is_empty() => format!("Kept on this computer and synced with {}.", a.workspace),
        Some(_) => "Kept on this computer and synced with Soroi.".to_string(),
        None => "Kept on this computer. Connect Soroi in Settings to use them on the web too.".to_string(),
    };
    let sub = p.layout(sub, font(W::Regular, 13.0), t.subtle, w);
    let head = head.with_max_y(head.max.y + sub.size().y - sub.rows[0].height());
    p.galley(head.left_top() + vec2(0.0, 38.0), sub, t.subtle);
    let mut act = None;
    let buttons = Rect::from_min_max(pos2(head.max.x - 300.0, head.min.y + 4.0), pos2(head.max.x, head.min.y + 36.0));
    ui.scope_builder(UiBuilder::new().max_rect(buttons).layout(Layout::right_to_left(Align::Center)), |ui| {
        if parts::button(ui, t, "Open a PDF", Btn::Primary, Some(Icon::Open), Some(&parts::key_hint("Ctrl+O"))).clicked() {
            act = Some(Act::Pick);
        }
    });
    let list = Rect::from_min_max(pos2(x, head.max.y + 24.0), pos2(x + w, full.max.y - 24.0));
    let recent: Vec<_> = app.lib.recent.iter().filter(|p| p.is_file()).take(8).cloned().collect();
    if app.lib.entries.is_empty() && recent.is_empty() {
        let r = Rect::from_min_size(list.min, vec2(w, 180.0));
        p.rect_filled(r, CornerRadius::same(12), t.surface);
        parts::icon(&p, r.center() - vec2(0.0, 30.0), Icon::Page, 26.0, t.muted);
        parts::text(&p, r.center() + vec2(0.0, 6.0), Align2::CENTER_CENTER, "No PDFs yet.", W::SemiBold, 14.0, t.text);
        parts::text(&p, r.center() + vec2(0.0, 28.0), Align2::CENTER_CENTER, "Open a PDF file, or drop one on this window.", W::Regular, 13.0, t.subtle);
    } else {
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if !app.lib.entries.is_empty() {
                    let n = app.lib.entries.len();
                    let (frame, _) = ui.allocate_exact_size(vec2(w, ROW_H * n as f32), Sense::hover());
                    let p = ui.painter().clone();
                    p.rect_filled(frame, CornerRadius::same(12), t.surface);
                    for (i, e) in app.lib.entries.iter().enumerate() {
                        let row = Rect::from_min_size(frame.min + vec2(0.0, ROW_H * i as f32), vec2(w, ROW_H));
                        let bin = Rect::from_center_size(pos2(row.max.x - 30.0, row.center().y), vec2(29.0, 29.0));
                        let folder = Rect::from_center_size(pos2(bin.min.x - 20.0, row.center().y), vec2(29.0, 29.0));
                        let copy = Rect::from_center_size(pos2(folder.min.x - 20.0, row.center().y), vec2(29.0, 29.0));
                        let main = Rect::from_min_max(row.min, pos2(copy.min.x - 6.0, row.max.y));
                        let resp = ui.interact(main, Id::unique(("pdf", &e.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            let round = CornerRadius { nw: if i == 0 { 12 } else { 0 }, sw: if i == n - 1 { 12 } else { 0 }, ne: 0, se: 0 };
                            p.rect_filled(main, round, t.overlay);
                        }
                        if resp.clicked() {
                            act = Some(Act::Open(e.id.clone()));
                        }
                        parts::icon(&p, pos2(row.min.x + 26.0, row.center().y), Icon::Page, 16.0, t.love);
                        let time = parts::text(&p, pos2(copy.min.x - 14.0, row.center().y), Align2::RIGHT_CENTER, &when(e.updated), W::Medium, 12.0, t.muted);
                        let unsynced = e.base.is_none() && app.account.is_some();
                        let room = time.min.x - row.min.x - 58.0 - if unsynced { 120.0 } else { 0.0 };
                        let title = layout::cut(&p, &e.name, W::Medium, 14.0, t.text, room);
                        let name = Align2::LEFT_CENTER.anchor_size(pos2(row.min.x + 46.0, row.center().y - 8.0), title.size());
                        p.galley(name.min, title, t.text);
                        let pages = if e.pages == 1 { "1 page".to_string() } else { format!("{} pages", e.pages) };
                        parts::text(&p, pos2(row.min.x + 46.0, row.center().y + 10.0), Align2::LEFT_CENTER, &format!("{pages} · {}", format_bytes(e.size)), W::Regular, 12.0, t.muted);
                        if unsynced {
                            parts::tag(&p, t, pos2(name.max.x + 10.0, name.center().y), "Not synced yet", t.gold, false);
                        }
                        for (r, ic, tip, pick) in [
                            (copy, Icon::Copy, "Copy the file", Act::Copy as fn(String) -> Act),
                            (folder, Icon::Folder, super::SAVE_AND_SHOW, Act::Show),
                            (bin, Icon::Trash, "Delete this PDF", Act::Delete),
                        ] {
                            let b = ui.interact(r, Id::unique((tip, &e.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            if b.hovered() {
                                p.rect_filled(r, CornerRadius::same(8), t.overlay);
                            }
                            let c = if !b.hovered() { t.muted } else if ic == Icon::Trash { t.love } else { t.text };
                            parts::icon(&p, r.center(), ic, 15.0, c);
                            if b.on_hover_text(tip).clicked() {
                                act = Some(pick(e.id.clone()));
                            }
                        }
                    }
                }
                if !recent.is_empty() {
                    ui.add_space(28.0);
                    let (h, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                    parts::text(ui.painter(), h.left_center(), Align2::LEFT_CENTER, "Opened lately", W::SemiBold, 13.0, t.subtle);
                    ui.add_space(4.0);
                    let n = recent.len();
                    let (frame, _) = ui.allocate_exact_size(vec2(w, 40.0 * n as f32), Sense::hover());
                    let p = ui.painter().clone();
                    p.rect_filled(frame, CornerRadius::same(12), t.surface);
                    for (i, path) in recent.iter().enumerate() {
                        let row = Rect::from_min_size(frame.min + vec2(0.0, 40.0 * i as f32), vec2(w, 40.0));
                        let resp = ui.interact(row, Id::unique(("recent", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            let round = CornerRadius { nw: if i == 0 { 12 } else { 0 }, ne: if i == 0 { 12 } else { 0 }, sw: if i == n - 1 { 12 } else { 0 }, se: if i == n - 1 { 12 } else { 0 } };
                            p.rect_filled(row, round, t.overlay);
                        }
                        let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                        let title = layout::cut(&p, &name, W::Medium, 13.0, t.text, w - 40.0);
                        let r = Align2::LEFT_CENTER.anchor_size(pos2(row.min.x + 20.0, row.center().y), title.size());
                        p.galley(r.min, title, t.text);
                        let dir = path.parent().map_or(String::new(), |d| d.display().to_string());
                        let dir = crate::util::home_short(&dir);
                        let room = row.max.x - r.max.x - 32.0;
                        if room > 40.0 {
                            let dir = layout::cut(&p, &dir, W::Regular, 12.0, t.muted, room);
                            let at = Align2::LEFT_CENTER.anchor_size(pos2(r.max.x + 12.0, row.center().y), dir.size());
                            p.galley(at.min, dir, t.muted);
                        }
                        if resp.clicked() {
                            act = Some(Act::OpenFile(path.clone()));
                        }
                    }
                }
            });
        });
    }
    let ctx = ui.ctx().clone();
    match act {
        Some(Act::Open(id)) => app.open_entry(&id),
        Some(Act::Copy(id)) => app.copy_entry(&id),
        Some(Act::Show(id)) => app.show_entry(&id),
        Some(Act::Delete(id)) => app.ask = Some(Ask::Delete(id)),
        Some(Act::OpenFile(p)) => app.open_file(&p),
        Some(Act::Pick) => app.pick_file(&ctx, Purpose::Open),
        None => {}
    }
}
