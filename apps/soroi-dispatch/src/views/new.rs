use eframe::egui::{self, Id};

use super::modal;
use crate::app::App;
use crate::format;
use crate::theme::Theme;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let folder = format::tilde(&app.settings.folder_path());
    let several = app.accounts.len() > 1;
    let Some(f) = &mut app.new else { return };
    let login = app.accounts.iter().find(|a| a.name == f.account).map_or(String::new(), |a| {
        if a.email.is_empty() { format!(" on {}", a.name) } else { format!(" on {} ({})", a.name, a.email) }
    });
    modal::show(ctx, t, "new-task", 640.0, |ui| {
        let note = format!("Claude Code starts in {folder}{login} and works until it needs you.");
        modal::heading(ui, t, "New task", &note);
        let focus = std::mem::take(&mut f.focus);
        let hint = "Like you would ask Claude Code. The first line becomes the card title.";
        modal::area(ui, t, Id::unique("dispatch-new-prompt"), &mut f.prompt, hint, 180.0, focus);
        modal::error(ui, t, f.error.as_deref());
        let mut keys = vec![("Enter", "Start"), ("Shift Enter", "New line"), ("Ctrl S", "Save to Todo")];
        if several {
            keys.push(("Tab", "Other login"));
        }
        keys.push(("Esc", "Cancel"));
        modal::hints(ui, t, &keys);
    });
}
