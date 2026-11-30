pub mod bar;
mod battery;
mod idle;
mod lid;
mod profiles;
pub mod theme_menu;
mod topbar;

use eframe::egui::{
    self, Align, Align2, Color32, Layout, Margin, Sense, Ui, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

/// Below this width the cards stack in one column.
const TWO_COLUMNS: f32 = 980.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    if app.snap.is_none() {
        return;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 0.0);
        if ui.available_width() >= TWO_COLUMNS {
            ui.columns(2, |cols| {
                battery::show(&mut cols[0], t, app);
                profiles::show(&mut cols[0], t, app);
                idle::show(&mut cols[1], t, app);
                lid::show(&mut cols[1], t, app);
            });
        } else {
            battery::show(ui, t, app);
            idle::show(ui, t, app);
            profiles::show(ui, t, app);
            lid::show(ui, t, app);
        }
        // Room for the apply bar, so it never covers the last card.
        ui.add_space(84.0);
    });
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

/// A panel with an icon, a title and a muted line under it.
pub fn card(ui: &mut Ui, t: &Theme, ic: Icon, name: &str, sub: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(t.surface).corner_radius(10).inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter();
        let tile = egui::Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(32.0, 32.0));
        p.rect_filled(tile, 8, Theme::tint(t.iris, 0.14));
        parts::icon(p, tile.center(), ic, 16.0, t.iris);
        let x = tile.max.x + 12.0;
        parts::text(p, pos2(x, r.center().y - 8.0), Align2::LEFT_CENTER, name, W::SemiBold, 15.0, t.text);
        clipped(ui, pos2(x, r.center().y + 10.0), sub, W::Medium, 12.0, t.muted, r.max.x - x);
        ui.add_space(14.0);
        add(ui);
    });
    ui.add_space(14.0);
}

/// A small heading with space above it.
pub fn label(ui: &mut Ui, t: &Theme, name: &str, note: Option<&str>) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let p = ui.painter();
    let n = parts::text(p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, name, W::SemiBold, 12.5, t.subtle);
    if let Some(s) = note {
        clipped(ui, pos2(n.max.x + 10.0, r.center().y + 0.5), s, W::Medium, 11.5, t.muted, r.max.x - n.max.x - 10.0);
    }
}

pub const LABEL_W: f32 = 132.0;

/// Label on the left, value after it. Long values get cut with an ellipsis.
pub fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, c: Option<Color32>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let mid = r.center().y;
    parts::text(ui.painter(), pos2(r.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    clipped(ui, pos2(r.min.x + LABEL_W, mid), value, W::Medium, 12.5, c.unwrap_or(t.text), r.width() - LABEL_W);
}

/// Muted text that wraps, for notes under a section.
pub fn note(ui: &mut Ui, t: &Theme, s: &str, c: Option<Color32>) {
    ui.add_space(8.0);
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(W::Medium, 11.5), color: c.unwrap_or(t.muted), ..Default::default() });
    job.wrap.max_width = ui.available_width();
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, t.muted);
}

/// Text cut to fit `width`, painted from the left center.
pub fn clipped(ui: &Ui, pos: egui::Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) -> egui::Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.painter().layout_job(job);
    let at = pos2(pos.x, pos.y - g.size().y / 2.0);
    let r = egui::Rect::from_min_size(at, g.size());
    ui.painter().galley(at, g, c);
    r
}

/// A row of choice chips that wraps. Returns the index clicked.
pub fn chips(ui: &mut Ui, t: &Theme, labels: &[(String, bool)], enabled: bool) -> Option<usize> {
    let mut hit = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (i, (l, on)) in labels.iter().enumerate() {
            if parts::chip(ui, t, l, *on, enabled && !on).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// A label on the left and right-aligned content, 36 px high.
pub fn row<R>(ui: &mut Ui, t: &Theme, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(0.0, 30.0), Sense::hover());
        clipped(ui, pos2(r.min.x, r.center().y), label, W::Medium, 13.0, t.text, w - 280.0);
        ui.with_layout(Layout::right_to_left(Align::Center), add).inner
    })
    .inner
}

