pub mod cards;
pub mod detail;
pub mod list;
pub mod modals;
pub mod theme_menu;
mod topbar;

use eframe::egui::{Align2, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    cards::show(ui, t, app);
    ui.add_space(14.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let gap = 14.0;
    let list_w = (rect.width() * 0.4).clamp(360.0, 500.0);
    let left = Rect::from_min_size(rect.min, vec2(list_w, rect.height()));
    let right = Rect::from_min_max(pos2(left.max.x + gap, rect.min.y), rect.max);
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

#[allow(clippy::too_many_arguments)]
/// A framed one-line text field with an optional leading icon. Returns the edit's response.
pub fn field(ui: &mut Ui, t: &Theme, rect: Rect, id: eframe::egui::Id, text: &mut String, hint: &str, ic: Option<Icon>, password: bool) -> eframe::egui::Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.base.lerp_to_gamma(t.surface, 0.5), stroke, StrokeKind::Inside);
    let mut left = rect.min.x + 12.0;
    if let Some(ic) = ic {
        parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), ic, 14.0, if focused { t.iris } else { t.muted });
        left = rect.min.x + 34.0;
    }
    let inner = Rect::from_min_max(pos2(left, rect.min.y + 1.0), pos2(rect.max.x - 34.0, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(eframe::egui::Frame::NONE)
        .hint_text(eframe::egui::RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .password(password)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}
