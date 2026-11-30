pub mod bar;
mod canvas;
mod detail;
mod list;
pub mod theme_menu;
mod topbar;

use eframe::egui::{
    Align2, CornerRadius, Rect, Sense, Stroke, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::app::App;
use crate::theme::parts;
use crate::theme::{Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let gap = 14.0;
    let canvas_h = (rect.height() * 0.46).clamp(240.0, 420.0);
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), canvas_h));
    let rest = Rect::from_min_max(pos2(rect.min.x, top.max.y + gap), rect.max);
    let list_w = (rest.width() * 0.42).clamp(340.0, 470.0);
    let left = Rect::from_min_size(rest.min, vec2(list_w, rest.height()));
    let right = Rect::from_min_max(pos2(left.max.x + gap, rest.min.y), rest.max);
    canvas::show(ui, t, app, top);
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| detail::show(ui, t, app));
}

/// Page name in Bold 20 with a muted subtitle on the same baseline.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let ns = parts::text_size(&p, name, W::Bold, 20.0);
    let ss = parts::text_size(&p, sub, W::Medium, 12.0);
    let (r, _) = ui.allocate_exact_size(vec2(ns.x + 10.0 + ss.x, ns.y.max(30.0)), Sense::hover());
    let n = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, name, W::Bold, 20.0, t.text);
    parts::text(&p, pos2(n.max.x + 10.0, n.bottom() - 1.0), Align2::LEFT_BOTTOM, sub, W::Medium, 12.0, t.muted);
}

/// A small heading with a hairline under it, and an optional count on the right.
pub fn section(ui: &mut Ui, t: &Theme, name: &str, note: Option<&str>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter();
    parts::text(p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, name, W::SemiBold, 12.0, t.subtle);
    if let Some(n) = note {
        parts::text(p, pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, n, W::Medium, 11.0, t.muted);
    }
    p.hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(6.0);
}

pub const LABEL_W: f32 = 132.0;

/// Label on the left, value after it. Long values get cut with an ellipsis.
pub fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, mono: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    let mid = r.center().y;
    parts::text(p, pos2(r.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    let w = if mono { W::Mono } else { W::Medium };
    let mut job = LayoutJob::single_section(value.to_string(), TextFormat { font_id: font(w, 12.5), color: t.text, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(r.width() - LABEL_W - 8.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.min.x + LABEL_W, mid - g.size().y / 2.0), g, t.text);
}

/// Text cut to fit `width`, painted from the left center.
pub fn clipped(ui: &Ui, pos: eframe::egui::Pos2, s: &str, w: W, size: f32, c: eframe::egui::Color32, width: f32) -> Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.painter().layout_job(job);
    let at = pos2(pos.x, pos.y - g.size().y / 2.0);
    let r = Rect::from_min_size(at, g.size());
    ui.painter().galley(at, g, c);
    r
}

/// The card fill every panel sits on.
pub fn card(ui: &Ui, t: &Theme, r: Rect) {
    ui.painter().rect_filled(r, CornerRadius::same(10), t.surface);
}
