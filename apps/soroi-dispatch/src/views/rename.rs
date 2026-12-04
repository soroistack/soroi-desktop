use eframe::egui::{self, Id};

use super::modal;
use crate::app::App;
use crate::theme::Theme;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(r) = &mut app.rename else { return };
    modal::show(ctx, t, "rename", 520.0, |ui| {
        modal::heading(ui, t, "Rename task", "");
        let focus = std::mem::take(&mut r.focus);
        modal::line(ui, t, Id::unique("dispatch-rename"), &mut r.title, "What the card says", false, focus);
        modal::hints(ui, t, &[("Enter", "Save"), ("Esc", "Cancel")]);
    });
}
