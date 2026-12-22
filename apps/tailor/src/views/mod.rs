mod appearance;
mod apps;
mod cursor;
mod display;
mod fonts;
mod keyboard;
mod macos;
mod network;
mod pointer;
pub mod popup;
pub mod shortcuts;
mod sidebar;
pub mod theme_menu;
mod topbar;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};

use crate::app::{App, Page};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    // In a narrow window the pages go on top.
    let narrow = rect.width() < 700.0;
    let (side, body, pad) = if narrow {
        let side = Rect::from_min_size(rect.min, vec2(rect.width(), sidebar::tabs_height(app) + 16.0));
        (side, Rect::from_min_max(pos2(rect.min.x, side.max.y + 12.0), rect.max), vec2(16.0, 14.0))
    } else {
        let side_w = (rect.width() * 0.24).clamp(220.0, 280.0);
        let side = Rect::from_min_size(rect.min, vec2(side_w, rect.height()));
        (side, Rect::from_min_max(pos2(side.max.x + 14.0, rect.min.y), rect.max), vec2(26.0, 20.0))
    };
    card(ui, t, side);
    card(ui, t, body);
    if narrow {
        ui.scope_builder(UiBuilder::new().max_rect(side.shrink(8.0)), |ui| sidebar::tabs(ui, t, app));
    } else {
        ui.scope_builder(UiBuilder::new().max_rect(side.shrink2(vec2(10.0, 12.0))), |ui| sidebar::show(ui, t, app));
    }
    let inner = body.shrink2(pad);
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        if cfg!(target_os = "macos") && !app.demo {
            ScrollArea::vertical().id_salt(app.page.key()).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.0);
                macos::show(ui, t, app);
            });
            return;
        }
        let Some(_) = &app.snap else {
            let p = ui.painter();
            parts::spinner(p, inner.center() - vec2(0.0, 12.0), 9.0, t.iris, ui.input(|i| i.time));
            parts::text(p, inner.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Reading your settings", W::Medium, 12.0, t.muted);
            return;
        };
        ScrollArea::vertical().id_salt(app.page.key()).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            match app.page {
                Page::Appearance => appearance::show(ui, t, app),
                Page::Fonts => fonts::show(ui, t, app),
                Page::Cursor => cursor::show(ui, t, app),
                Page::Keyboard => keyboard::show(ui, t, app),
                Page::Shortcuts => shortcuts::show(ui, t, app),
                Page::Pointer => pointer::show(ui, t, app),
                Page::Display => display::show(ui, t, app),
                Page::Apps => apps::show(ui, t, app),
                Page::Network => network::show(ui, t, app),
            }
            ui.add_space(12.0);
        });
    });
}

/// Page name in Bold 20 with a muted line under it.
pub fn page_head(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let sub = wrapped(ui, sub, W::Medium, 12.0, t.muted, ui.available_width());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (32.0 + sub.size().y).max(50.0)), Sense::hover());
    let p = ui.painter();
    parts::text(p, r.min + vec2(0.0, 2.0), Align2::LEFT_TOP, name, W::Bold, 20.0, t.text);
    p.galley(r.min + vec2(0.0, 32.0), sub, t.muted);
    ui.add_space(6.0);
}

/// A small heading with a hairline under it, and an optional note on the right.
pub fn section(ui: &mut Ui, t: &Theme, name: &str, note: Option<&str>) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter();
    let mut right = r.max.x;
    if let Some(n) = note {
        right = parts::text(p, pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, n, W::Medium, 11.5, t.muted).min.x - 12.0;
    }
    let g = layout::cut(p, name, W::SemiBold, 13.0, t.subtle, right - r.min.x);
    p.galley(Align2::LEFT_CENTER.anchor_size(pos2(r.min.x, r.center().y), g.size()).min, g, t.subtle);
    p.hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(8.0);
}

pub const LABEL_W: f32 = 230.0;
/// A row narrower than this has its control under the label.
pub const NARROW_ROW: f32 = 480.0;

/// A setting: its name and an optional note on the left, the control on the right.
pub fn row(ui: &mut Ui, t: &Theme, label: &str, note: &str, control: impl FnOnce(&mut Ui)) {
    let top = ui.cursor().min;
    let width = ui.available_width();
    let narrow = width < NARROW_ROW;
    let note_g = (!note.is_empty()).then(|| wrapped(ui, note, W::Medium, 11.5, t.muted, if narrow { width } else { LABEL_W - 16.0 }));
    let left_h = 20.0 + note_g.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    let at = if narrow { vec2(0.0, left_h + if note.is_empty() { 6.0 } else { 12.0 }) } else { vec2(LABEL_W, 0.0) };
    let ctrl = ui
        .scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(top + at, vec2(width - at.x, 400.0))), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                control(ui);
            })
            .response
            .rect
        })
        .inner;
    let h = if narrow { at.y + ctrl.height() } else { left_h.max(ctrl.height()).max(30.0) };
    let p = ui.painter();
    // The label lines up with the first row of controls, which are about 28 px high.
    let label_y = top.y + 5.0;
    parts::text(p, pos2(top.x, label_y), Align2::LEFT_TOP, label, W::SemiBold, 13.0, t.text);
    if let Some(g) = note_g {
        p.galley(pos2(top.x, label_y + 20.0), g, t.muted);
    }
    ui.allocate_rect(Rect::from_min_size(top, vec2(width, h)), Sense::hover());
    ui.add_space(12.0);
}

pub fn wrapped(ui: &Ui, s: &str, w: W, size: f32, c: Color32, width: f32) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap.max_width = width;
    ui.painter().layout_job(job)
}

/// A wrapped muted paragraph across the page.
pub fn para(ui: &mut Ui, t: &Theme, s: &str) {
    let g = wrapped(ui, s, W::Medium, 12.0, t.muted, ui.available_width());
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, t.muted);
    ui.add_space(8.0);
}

/// A tinted note with an icon and an optional button. Returns true when the button is clicked.
pub fn notice(ui: &mut Ui, t: &Theme, c: Color32, s: &str, button: Option<&str>) -> bool {
    let width = ui.available_width();
    let btn_w = button.map_or(0.0, |b| parts::text_size(ui.painter(), b, W::SemiBold, 12.0).x + 40.0);
    let g = wrapped(ui, s, W::Medium, 12.5, t.text, width - 52.0 - btn_w);
    let h = (g.size().y + 22.0).max(46.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(8), Theme::tint(c, 0.12));
    parts::icon(&p, pos2(r.min.x + 20.0, r.center().y), Icon::Info, 15.0, c);
    p.galley(pos2(r.min.x + 38.0, r.center().y - g.size().y / 2.0), g, t.text);
    let mut clicked = false;
    if let Some(b) = button {
        let br = Rect::from_min_max(pos2(r.max.x - btn_w, r.min.y), r.max);
        ui.scope_builder(UiBuilder::new().max_rect(br).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add_space(10.0);
            clicked = parts::button(ui, t, b, Btn::Secondary, None).clicked();
        });
    }
    ui.add_space(10.0);
    clicked
}

/// The card fill every panel sits on.
pub fn card(ui: &Ui, t: &Theme, r: Rect) {
    ui.painter().rect_filled(r, CornerRadius::same(10), t.surface);
}

/// Lays out `n` tiles of at least `min_w` wide in rows. Calls `tile` with each index and rect.
pub fn grid(ui: &mut Ui, n: usize, min_w: f32, h: f32, mut tile: impl FnMut(&mut Ui, usize, Rect)) {
    let gap = 12.0;
    let width = ui.available_width();
    let cols = (((width + gap) / (min_w + gap)).floor() as usize).max(1);
    let w = (width - gap * (cols - 1) as f32) / cols as f32;
    let rows = n.div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(width, (rows as f32 * (h + gap) - gap).max(0.0)), Sense::hover());
    for i in 0..n {
        let (r, c) = (i / cols, i % cols);
        let rect = Rect::from_min_size(area.min + vec2(c as f32 * (w + gap), r as f32 * (h + gap)), vec2(w, h));
        tile(ui, i, rect);
    }
    ui.add_space(4.0);
}

/// Selection outline and check badge for a chosen tile.
pub fn chosen(ui: &Ui, t: &Theme, r: Rect, on: bool, hover: f32) {
    let p = ui.painter();
    if on {
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(2.0, t.iris), eframe::egui::StrokeKind::Outside);
        let c = pos2(r.max.x - 20.0, r.max.y - 18.0);
        p.circle_filled(c, 9.0, t.iris);
        parts::icon(p, c, Icon::Check, 11.0, t.on_accent(t.iris));
    } else if hover > 0.0 {
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, t.hl_high.gamma_multiply(hover)), eframe::egui::StrokeKind::Outside);
    }
}

/// A button that shows the current choice and opens a list. Returns its response, whose rect anchors the list.
pub fn select(ui: &mut Ui, t: &Theme, label: &str, width: f32, open: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
    let hover = crate::theme::motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter().clone();
    let stroke = if open { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med.lerp_to_gamma(t.hl_high, hover)) };
    p.rect(r, CornerRadius::same(8), t.overlay, stroke, eframe::egui::StrokeKind::Inside);
    let mut job = LayoutJob::single_section(label.to_string(), TextFormat { font_id: font(W::SemiBold, 12.5), color: t.text, ..Default::default() });
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(width - 44.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.min.x + 12.0, r.center().y - g.size().y / 2.0), g, t.text);
    parts::icon(&p, pos2(r.max.x - 18.0, r.center().y), Icon::Chevron, 13.0, t.subtle);
    resp
}
