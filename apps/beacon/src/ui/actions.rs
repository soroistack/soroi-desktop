use eframe::egui::{self, Align2, Id, Margin, Order, Rect, Sense, Stroke, pos2, vec2};

use crate::items::Action;
use crate::theme::parts;
use crate::theme::{Theme, W};

const W_: f32 = 300.0;

/// The Ctrl+K menu, above the footer's right end. Returns the action the user clicked, and the menu's rect.
pub fn show(
    ctx: &egui::Context,
    t: &Theme,
    title: &str,
    actions: &[Action],
    selected: usize,
    footer: Rect,
) -> (Option<usize>, Rect) {
    let mut clicked = None;
    let area = egui::Area::new(Id::unique("beacon-actions-menu"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(footer.max.x - 10.0, footer.min.y - 8.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(6)).shadow(t.shadow()).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (head, _) = ui.allocate_exact_size(vec2(W_, 26.0), Sense::hover());
                let p = ui.painter().clone();
                let title = if title.chars().count() > 34 {
                    format!("{}…", title.chars().take(33).collect::<String>())
                } else {
                    title.to_string()
                };
                parts::text(
                    &p,
                    head.left_center() + vec2(10.0, 0.0),
                    Align2::LEFT_CENTER,
                    &title,
                    W::SemiBold,
                    11.5,
                    t.muted,
                );
                let (sep, _) = ui.allocate_exact_size(vec2(W_, 5.0), Sense::hover());
                p.hline(sep.x_range().shrink(6.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                for (i, a) in actions.iter().enumerate() {
                    if parts::menu_item(ui, t, a.icon, &a.title, a.hint, i == selected, W_).clicked() {
                        clicked = Some(i);
                    }
                }
            });
        });
    (clicked, area.response.rect)
}
