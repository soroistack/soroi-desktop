//! Asks for the password of a locked zip or 7z file, then extracts it.

use eframe::egui::{self, Id, Key, Margin, Modifiers};

use super::connect::field;
use crate::app::App;
use crate::fs::ops;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(ask) = &mut app.password else { return };
    let name = ask.archives.first().map(|a| ops::name_of(a)).unwrap_or_default();
    let mut go = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut cancel = false;
    let modal = egui::Modal::new(Id::unique("burrow-password"))
        .backdrop_color(t.shade(110))
        .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(crate::theme::layout::dialog_width(ctx, 420.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(egui::RichText::new(format!("\u{201c}{name}\u{201d} is locked")).font(font(W::SemiBold, 16.0)).color(t.text));
            let (body, color) = if ask.wrong { ("That password did not work. Try again.", t.love) } else { ("Type its password to extract it.", t.subtle) };
            ui.label(egui::RichText::new(body).font(font(W::Regular, 13.0)).color(color));
            let f = field(ui, t, "Password", &mut ask.text, true, "");
            if ui.ctx().memory(|m| m.focused().is_none()) {
                f.request_focus();
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if parts::button(ui, t, "Extract", Btn::Primary, Some(Icon::Download), Some("Enter")).clicked() {
                    go = true;
                }
                if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                    cancel = true;
                }
            });
        });
    if modal.should_close() {
        cancel = true;
    }
    if cancel {
        app.password = None;
        return;
    }
    if !go || ask.text.is_empty() {
        return;
    }
    let Some(ask) = app.password.take() else { return };
    app.start_extract(ctx, ask.archives, ask.dest, ask.own_folder, Some(ask.text));
}
