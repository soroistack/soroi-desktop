use eframe::egui::{self, Id, Key, Margin, Modifiers, RichText};

use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W, font};

/// Asks before a command that ends the session. Some(true) runs it, Some(false) cancels.
pub fn show(ctx: &egui::Context, t: &Theme, title: &str, body: &str, verb: &str) -> Option<bool> {
    let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut cancel = false;
    let modal = egui::Modal::new(Id::unique("beacon-confirm"))
        .backdrop_color(t.shade(110))
        .frame(
            parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()),
        )
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new(title).font(font(W::SemiBold, 16.0)).color(t.text));
            ui.label(RichText::new(body).font(font(W::Regular, 13.0)).color(t.subtle));
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if parts::button(ui, t, verb, Btn::Danger, Some("Enter")).clicked() {
                    run = true;
                }
                if parts::button(ui, t, "Cancel", Btn::Ghost, Some("Esc")).clicked() {
                    cancel = true;
                }
            });
        });
    if modal.should_close() {
        cancel = true;
    }
    if run {
        Some(true)
    } else if cancel {
        Some(false)
    } else {
        None
    }
}
