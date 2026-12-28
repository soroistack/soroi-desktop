pub mod detail;
pub mod list;
pub mod theme_menu;
mod topbar;

use eframe::egui::{Align2, CornerRadius, Rect, Sense, TextEdit, Ui, UiBuilder, pos2};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let list_w = (rect.width() * 0.4).clamp(340.0, 480.0);
    let (left, right) = layout::split(rect, list_w, 14.0, 400.0);
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| detail::show(ui, t, app));
}

/// A one-line text field with a leading icon. Focus shows as a brighter fill, not an outline.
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
    let fill = if focused { t.overlay } else { t.surface };
    p.rect_filled(rect, CornerRadius::same(8), fill);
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
