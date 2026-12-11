//! The window with nothing playing: a drop zone and the recent files with where they stopped.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::fmt;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

pub const RECENT: usize = 8;
const ROW_H: f32 = 54.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(area, CornerRadius::ZERO, t.base);
    let recent: Vec<(String, String, f32, String)> = app
        .history
        .recent(RECENT)
        .iter()
        .map(|e| {
            let status = if e.finished() {
                "Watched".to_string()
            } else if let Some(at) = e.resume() {
                if e.dur > 0.0 {
                    format!("{} of {}", fmt::time(at), fmt::time(e.dur))
                } else {
                    format!("At {}", fmt::time(at))
                }
            } else if e.dur > 0.0 {
                fmt::time(e.dur)
            } else {
                String::new()
            };
            (e.source.clone(), e.name(), e.progress(), status)
        })
        .collect();
    let w = (area.width() - 48.0).min(600.0);
    let zone_h = 196.0;
    let list_h = if recent.is_empty() { 0.0 } else { 40.0 + recent.len() as f32 * (ROW_H + 2.0) };
    let total = zone_h + list_h;
    let top = if total + 80.0 < area.height() { area.center().y - total / 2.0 } else { area.top() + 40.0 };
    let left = area.center().x - w / 2.0;

    let zone = Rect::from_min_size(pos2(left, top), vec2(w, zone_h));
    let resp = ui.interact(zone, Id::unique("drop-zone"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let dragging_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
    let hot = motion::toggle(&ctx, Id::unique("zone-hot"), resp.hovered() || dragging_files);
    p.rect_filled(zone, CornerRadius::same(18), t.surface.lerp_to_gamma(t.overlay, hot));
    let mark = Rect::from_center_size(pos2(zone.center().x, zone.top() + 58.0), vec2(48.0, 48.0));
    parts::brand(&p, t, mark);
    match &app.error {
        Some(e) => {
            parts::text(
                &p,
                pos2(zone.center().x, zone.top() + 112.0),
                Align2::CENTER_CENTER,
                e,
                W::SemiBold,
                15.0,
                t.readable(t.love, t.surface),
            );
            let how = if cfg!(target_os = "macos") {
                "brew install mpv"
            } else {
                "Arch: sudo pacman -S mpv  ·  Debian, Ubuntu: sudo apt install libmpv2"
            };
            parts::text(
                &p,
                pos2(zone.center().x, zone.top() + 142.0),
                Align2::CENTER_CENTER,
                how,
                W::Mono,
                12.0,
                t.subtle,
            );
        }
        None => {
            let head = if dragging_files { "Drop to play" } else { "Drop a video, a folder or a link" };
            parts::text(
                &p,
                pos2(zone.center().x, zone.top() + 112.0),
                Align2::CENTER_CENTER,
                head,
                W::SemiBold,
                16.0,
                t.text,
            );
            parts::text(
                &p,
                pos2(zone.center().x, zone.top() + 140.0),
                Align2::CENTER_CENTER,
                "O opens a file  ·  Ctrl+V plays a copied link",
                W::Medium,
                12.0,
                t.muted,
            );
        }
    }
    if resp.clicked() && app.error.is_none() {
        app.pick_media(&ctx);
    }
    if recent.is_empty() {
        return;
    }

    parts::text(&p, pos2(left + 12.0, zone.bottom() + 26.0), Align2::LEFT_CENTER, "RECENT", W::SemiBold, 11.0, t.muted);
    app.recent_sel = app.recent_sel.min(recent.len() - 1);
    let mut y = zone.bottom() + 40.0;
    let mut open: Option<String> = None;
    let mut forget: Option<String> = None;
    for (i, (src, title, progress, status)) in recent.iter().enumerate() {
        let r = Rect::from_min_size(pos2(left, y), vec2(w, ROW_H));
        y += ROW_H + 2.0;
        let resp = ui.interact(r, Id::unique(("recent", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(&ctx, Id::unique(("recent-hover", i)), resp.hovered());
        let selected = i == app.recent_sel;
        p.rect_filled(r, CornerRadius::same(10), parts::row_fill(t, hover, selected));
        let tile = Rect::from_center_size(pos2(r.left() + 30.0, r.center().y), vec2(34.0, 34.0));
        p.rect_filled(tile, CornerRadius::same(8), if selected { t.overlay } else { t.surface });
        parts::icon(
            &p,
            tile.center(),
            crate::views::panel::kind_icon(src),
            15.0,
            if selected { t.iris } else { t.subtle },
        );
        let x = r.left() + 60.0;
        let status_w = parts::text_size(&p, status, W::Medium, 12.0).x;
        let max = r.right() - x - status_w - 60.0;
        let name = parts::fit(&p, title, W::SemiBold, 13.0, max);
        parts::text(&p, pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.text);
        let place = parts::fit(&p, &fmt::place(src), W::Medium, 11.0, max);
        parts::text(&p, pos2(x, r.center().y + 9.0), Align2::LEFT_CENTER, &place, W::Medium, 11.0, t.muted);
        let close = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(24.0, 24.0));
        let status_x = r.right() - 46.0;
        parts::text(&p, pos2(status_x, r.center().y - 5.0), Align2::RIGHT_CENTER, status, W::Medium, 12.0, t.subtle);
        let bar = Rect::from_min_size(pos2(status_x - 96.0, r.center().y + 9.0), vec2(96.0, 3.0));
        if *progress > 0.0 {
            p.rect_filled(bar, CornerRadius::same(2), t.hl_med);
            let done = Rect::from_min_size(bar.min, vec2(bar.width() * progress, bar.height()));
            p.rect_filled(done, CornerRadius::same(2), t.iris);
        }
        let mut removed = false;
        if hover > 0.0 || selected {
            removed = parts::small_button(ui, t, Id::unique(("forget", i)), close, Icon::Close)
                .on_hover_text("Remove from the list")
                .clicked();
        }
        if removed {
            forget = Some(src.clone());
        } else if resp.clicked() {
            app.recent_sel = i;
            open = Some(src.clone());
        }
    }
    if let Some(src) = forget {
        app.history.remove(&src);
        app.history.save();
    }
    if let Some(src) = open {
        app.open(&[src]);
    }
}
