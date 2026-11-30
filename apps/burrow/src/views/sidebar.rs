use std::path::PathBuf;

use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use super::bar;
use crate::app::App;
use crate::format;
use crate::places::{Drive, Place};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const ROW_H: f32 = 32.0;
const DRIVE_H: f32 = 46.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let mut go: Option<PathBuf> = None;
    let mut empty_trash = false;
    let places = app.places.clone();
    let dir = app.dir.clone();
    let in_trash = app.in_trash();
    let inner = rect.shrink2(vec2(8.0, 10.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt("sidebar").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            head(ui, t, "Places");
            for pl in &places.places {
                let resp = place(ui, t, pl, dir == pl.path);
                if resp.clicked() {
                    go = Some(pl.path.clone());
                }
                if pl.icon == Icon::Trash {
                    resp.context_menu(|ui| {
                        if parts::menu_item(ui, t, Icon::Trash, "Empty trash", None, true, 190.0).clicked() {
                            empty_trash = true;
                            ui.close();
                        }
                    });
                }
            }
            if !places.bookmarks.is_empty() {
                ui.add_space(10.0);
                head(ui, t, "Bookmarks");
                for pl in &places.bookmarks {
                    if place(ui, t, pl, dir == pl.path).on_hover_text(pl.path.display().to_string()).clicked() {
                        go = Some(pl.path.clone());
                    }
                }
            }
            if !places.drives.is_empty() {
                ui.add_space(10.0);
                head(ui, t, "Drives");
                for d in &places.drives {
                    if drive(ui, t, d, !in_trash && dir == d.mount).clicked() {
                        go = Some(d.mount.clone());
                    }
                }
            }
        });
    });
    if let Some(p) = go {
        app.go(ui.ctx(), p, true);
    }
    if empty_trash {
        app.ask_empty_trash();
    }
}

fn head(ui: &mut Ui, t: &Theme, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x + 10.0, r.center().y + 2.0), Align2::LEFT_CENTER, label, W::SemiBold, 11.0, t.muted);
}

fn row_bg(ui: &Ui, t: &Theme, r: Rect, on: bool, hover: bool) {
    let p = ui.painter();
    if on {
        p.rect_filled(r, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        p.rect_filled(Rect::from_min_size(pos2(r.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(r, CornerRadius::same(6), t.overlay);
    }
}

fn place(ui: &mut Ui, t: &Theme, pl: &Place, on: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    row_bg(ui, t, r, on, resp.hovered());
    let p = ui.painter();
    let c = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
    parts::icon(p, pos2(r.min.x + 20.0, r.center().y), pl.icon, 15.0, c);
    let label_c = if on { t.iris } else { t.text };
    let w = if on { W::SemiBold } else { W::Medium };
    let clip = Rect::from_min_max(pos2(r.min.x + 36.0, r.min.y), pos2(r.max.x - 6.0, r.max.y));
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, r.center().y), Align2::LEFT_CENTER, &pl.label, w, 13.0, label_c);
    resp
}

fn drive(ui: &mut Ui, t: &Theme, d: &Drive, on: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), DRIVE_H), Sense::click());
    let tip = format!(
        "{}\n{} of {} used",
        d.mount.display(),
        format::size(d.total.saturating_sub(d.free)),
        format::size(d.total)
    );
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    row_bg(ui, t, r, on, resp.hovered());
    let p = ui.painter();
    let top = r.min.y + 16.0;
    let c = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
    parts::icon(p, pos2(r.min.x + 20.0, top), Icon::Drive, 15.0, c);
    let free = format!("{} free", format::size(d.free));
    let fr = parts::text(p, pos2(r.max.x - 10.0, top), Align2::RIGHT_CENTER, &free, W::Medium, 11.0, t.muted);
    let clip = Rect::from_min_max(pos2(r.min.x + 36.0, r.min.y), pos2(fr.min.x - 6.0, r.max.y));
    let label_c = if on { t.iris } else { t.text };
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, top), Align2::LEFT_CENTER, &d.label, W::Medium, 13.0, label_c);
    let track = Rect::from_min_max(pos2(r.min.x + 36.0, r.max.y - 13.0), pos2(r.max.x - 10.0, r.max.y - 9.0));
    bar(p, t, track, d.used_frac());
    resp
}
