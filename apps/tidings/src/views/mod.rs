pub mod detail;
pub mod list;
pub mod theme_menu;
mod topbar;

use eframe::egui::{Align2, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let list_w = (rect.width() * 0.44).clamp(380.0, 560.0);
    let (mut left, mut right) = layout::split(rect, list_w, 14.0, 400.0);
    if left.height() < 200.0 {
        // The filter and the chips take most of a low list.
        left.max.y += 40.0;
        right.min.y += 40.0;
    }
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| detail::show(ui, t, app));
}

/// A framed one-line text field with a leading icon. Returns the edit's response.
pub fn field(
    ui: &mut Ui,
    t: &Theme,
    rect: Rect,
    id: eframe::egui::Id,
    text: &mut String,
    hint: &str,
    ic: Icon,
) -> eframe::egui::Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.base.lerp_to_gamma(t.surface, 0.5), stroke, StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), ic, 14.0, if focused { t.iris } else { t.muted });
    let inner =
        Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - 34.0, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(eframe::egui::Frame::NONE)
        .hint_text(eframe::egui::RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}
