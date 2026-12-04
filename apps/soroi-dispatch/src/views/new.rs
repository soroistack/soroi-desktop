use eframe::egui::{self, Id};

use super::modal;
use crate::app::App;
use crate::format;
use crate::theme::Theme;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let folder = format::tilde(&app.settings.folder_path());
    let Some(f) = &mut app.new else { return };
    modal::show(ctx, t, "new-task", 640.0, |ui| {
        let note =
            format!("Claude Code starts in {folder} and works until it needs you. Change the folder in Settings.");
        modal::heading(ui, t, "New task", &note);
        let focus = std::mem::take(&mut f.focus);
        let hint = "Like you would ask Claude Code. The first line becomes the card title.";
        modal::area(ui, t, Id::unique("dispatch-new-prompt"), &mut f.prompt, hint, 180.0, focus);
        modal::error(ui, t, f.error.as_deref());
        modal::hints(
            ui,
            t,
            &[("Enter", "Start"), ("Shift Enter", "New line"), ("Ctrl S", "Save to Todo"), ("Esc", "Cancel")],
        );
    });
}
