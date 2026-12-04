use eframe::egui::{self, Align2, Id, pos2};

use super::modal;
use crate::app::{App, MODE_ROW, THEME_ROW, themes};
use crate::settings::MODES;
use crate::theme::parts;
use crate::theme::{Choice, Theme, W};

pub fn field_id(row: usize) -> Id {
    Id::unique(("dispatch-settings", row))
}

fn mode_note(mode: &str) -> &'static str {
    match mode {
        "auto" => "The same auto mode as in the Claude Code terminal.",
        "acceptEdits" => "Edits files without asking. Asks before commands.",
        "manual" => "Asks before every edit and command.",
        "plan" => "Only reads and plans. Changes nothing.",
        "dontAsk" => "Never asks. What is not allowed in your settings is denied.",
        "bypassPermissions" => "Never asks and allows everything.",
        "" => "Claude Code's own default from its settings.",
        _ => "A mode Dispatch does not know. Claude Code gets it as it is.",
    }
}

/// A row picked with Left and Right: the value on top, a note below. Returns true when clicked.
fn picker(ui: &mut eframe::egui::Ui, t: &Theme, on: bool, value: &str, mono: bool, note: &str) -> bool {
    let (r, resp) = modal::frame(ui, t, 52.0, on);
    let p = ui.painter().with_clip_rect(r);
    parts::text(
        &p,
        pos2(r.min.x + 12.0, r.min.y + 16.0),
        Align2::LEFT_CENTER,
        value,
        if mono { W::MonoMedium } else { W::SemiBold },
        13.0,
        t.text,
    );
    parts::text(&p, pos2(r.min.x + 12.0, r.min.y + 36.0), Align2::LEFT_CENTER, note, W::Medium, 12.0, t.muted);
    resp.clicked()
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(f) = &mut app.settings_form else { return };
    let focus = std::mem::take(&mut f.focus);
    if focus && (f.row == MODE_ROW || f.row == THEME_ROW) {
        ctx.memory_mut(|m| m.stop_text_input());
    }
    let at = |row: usize| focus && f.row == row;
    let mut cycle = None;
    modal::show(ctx, t, "settings", 600.0, |ui| {
        modal::heading(ui, t, "Settings", "Saved in ~/.config/soroi-dispatch/settings. New turns use them.");
        modal::label(ui, t, "Start folder for new tasks");
        modal::line(ui, t, field_id(0), &mut f.folder, "~/Code. Empty: your home folder", true, at(0));
        ui.add_space(10.0);
        modal::label(ui, t, "Claude config folder (CLAUDE_CONFIG_DIR): which login and settings");
        let hint = "~/.claude-personal. Empty: Claude Code's default";
        modal::line(ui, t, field_id(1), &mut f.config_dir, hint, true, at(1));
        ui.add_space(10.0);
        modal::label(ui, t, "Permission mode  \u{00b7}  \u{2190} \u{2192} to change");
        let name = if f.mode.is_empty() { "default" } else { f.mode.as_str() };
        if picker(ui, t, f.row == MODE_ROW, name, true, mode_note(&f.mode)) {
            cycle = Some(MODE_ROW);
        }
        ui.add_space(10.0);
        modal::label(ui, t, "Model");
        modal::line(ui, t, field_id(3), &mut f.model, "opus or sonnet. Empty: Claude Code's default", true, at(3));
        ui.add_space(10.0);
        modal::label(ui, t, "Claude Code program");
        modal::line(ui, t, field_id(4), &mut f.claude, "Empty: claude on your PATH", true, at(4));
        ui.add_space(10.0);
        modal::label(ui, t, "Theme  \u{00b7}  \u{2190} \u{2192} to change");
        let (name, note) = match f.theme {
            Choice::System => ("System", "Follows the light or dark setting of your desktop."),
            Choice::Fixed(p) => (p.label(), "The same in light and dark desktops."),
        };
        if picker(ui, t, f.row == THEME_ROW, name, false, note) {
            cycle = Some(THEME_ROW);
        }
        modal::error(ui, t, f.error.as_deref());
        modal::hints(ui, t, &[("Enter", "Save"), ("Tab", "Next"), ("\u{2190} \u{2192}", "Change"), ("Esc", "Cancel")]);
    });
    if let Some(row) = cycle {
        f.row = row;
        if row == MODE_ROW {
            let i = MODES.iter().position(|m| *m == f.mode).map_or(0, |i| (i + 1) % MODES.len());
            f.mode = MODES[i].to_string();
        } else {
            let all = themes();
            let i = all.iter().position(|c| *c == f.theme).unwrap_or(0);
            f.theme = all[(i + 1) % all.len()];
        }
        ctx.memory_mut(|m| m.stop_text_input());
    }
}
