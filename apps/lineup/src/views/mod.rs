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
use crate::theme::{Theme, W, font, layout};

const MIN_DETAIL: f32 = 400.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let gap = 14.0;
    let list_w = (rect.width() * 0.42).clamp(340.0, 470.0);
    let narrow = rect.width() < list_w + gap + MIN_DETAIL;
    let canvas_h =
        if narrow { (rect.height() * 0.3).clamp(180.0, 260.0) } else { (rect.height() * 0.46).clamp(240.0, 420.0) };
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), canvas_h));
    let rest = Rect::from_min_max(pos2(rect.min.x, top.max.y + gap), rect.max);
    canvas::show(ui, t, app, top);
    // No room for the list too. A click in the arrangement selects a screen.
    if narrow && rest.height() < 320.0 {
        ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| detail::show(ui, t, app));
        return;
    }
    let (left, right) = layout::split(rest, list_w, gap, MIN_DETAIL);
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| detail::show(ui, t, app));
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
