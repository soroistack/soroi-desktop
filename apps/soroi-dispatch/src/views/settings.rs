use eframe::egui::{self, Align2, Id, Rect, Ui, pos2};

use super::modal;
use crate::app::{
    ACCOUNT_ROW, App, CLEANUP_ROW, CRASH_ROW, EFFORT_ROW, FOLDER_ROW, MODE_ROW, MODEL_ROW, NAME_ROW, PROGRAM_ROW,
    THEME_ROW, TICKETS_ROW, is_picker,
};
use crate::theme::parts;
use crate::theme::{Choice, Theme, W};

pub fn field_id(row: usize) -> Id {
    Id::unique(("dispatch-settings", row))
}

fn mode_note(mode: &str) -> &'static str {
    match mode {
        "auto" => "Like auto mode in the Claude Code terminal",
        "acceptEdits" => "Edits files without asking, asks before commands",
        "manual" => "Asks before every edit and command",
        "plan" => "Only reads and plans, changes nothing",
        "dontAsk" => "Never asks, denies what your settings do not allow",
        "bypassPermissions" => "Never asks, allows everything",
        "" => "Claude Code's own default",
        _ => "Claude Code gets it as it is",
    }
}

/// A one-line row picked with Left and Right: the value, then a note. Returns true when clicked.
fn picker(ui: &mut Ui, t: &Theme, on: bool, value: &str, mono: bool, note: &str) -> bool {
    let (r, resp) = modal::frame(ui, t, 36.0, on);
    let p = ui.painter().with_clip_rect(r.shrink(1.0));
    let w = if mono { W::MonoMedium } else { W::SemiBold };
    let vr = parts::text(&p, pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, value, w, 13.0, t.text);
    let clip = Rect::from_min_max(pos2(vr.max.x + 12.0, r.min.y), pos2(r.max.x - 36.0, r.max.y));
    let pn = p.with_clip_rect(clip);
    parts::text(&pn, pos2(vr.max.x + 12.0, r.center().y), Align2::LEFT_CENTER, note, W::Medium, 12.0, t.muted);
    let arrows = if on { t.subtle } else { t.hl_high };
    parts::text(
        &p,
        pos2(r.max.x - 12.0, r.center().y),
        Align2::RIGHT_CENTER,
        "\u{2190} \u{2192}",
        W::Medium,
        12.0,
        arrows,
    );
    resp.clicked()
}

/// The login's resets in one line, with where to see more.
fn resets_line(r: Option<&crate::resets::Resets>) -> String {
    match r {
        None => "not checked yet".into(),
        Some(r) if r.left == 0 => "none to use".into(),
        Some(r) => {
            let by = crate::format::date(r.use_by - 1);
            let first = if by.is_empty() { String::new() } else { format!(", the first by {by}") };
            format!("{} left{first}. Shift R on the board shows them", r.left)
        }
    }
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let accounts = app.accounts.clone();
    let app_resets = app.resets.clone();
    let Some(f) = &mut app.settings_form else { return };
    let model_id = app.skills.model(&f.account, &f.model).unwrap_or(&f.model).to_string();
    let focus = std::mem::take(&mut f.focus);
    if focus && is_picker(f.row) {
        ctx.memory_mut(|m| m.stop_text_input());
    }
    let at = |row: usize| focus && f.row == row;
    let mut clicked = None;
    let mut report = false;
    modal::show(ctx, t, "settings", 620.0, |ui| {
        modal::heading(ui, t, "Settings", "Saved in ~/.config/soroi-dispatch/settings. New turns use them.");
        let gap = |ui: &mut Ui| ui.add_space(6.0);

        modal::label(ui, t, "Start folder for new tasks");
        let hint = "~/Code. Empty: your home folder";
        modal::line(ui, t, field_id(FOLDER_ROW), &mut f.folder, hint, true, at(FOLDER_ROW));
        gap(ui);

        modal::label(ui, t, "Claude login for new tasks  \u{00b7}  u moves a task to another one");
        let a = accounts.iter().find(|a| a.name == f.account).or(accounts.first());
        // Where Dispatch found the login: plain claude, a shell alias or a ~/.claude-* folder.
        let note = a.map_or(String::new(), |a| {
            let found = match &a.dir {
                None => "plain claude".to_string(),
                Some(d) => format!("{} = {}", a.name, crate::format::tilde(d)),
            };
            let who = if a.email.is_empty() { "not logged in" } else { a.email.as_str() };
            format!("{who}  \u{00b7}  {found}")
        });
        let name = f.names.get(&f.account).map(|n| n.trim()).filter(|n| !n.is_empty()).unwrap_or(&f.account);
        if picker(ui, t, f.row == ACCOUNT_ROW, name, true, &note) {
            clicked = Some(ACCOUNT_ROW);
        }
        gap(ui);

        let resets = resets_line(app_resets.get(&f.account));
        modal::label(ui, t, &format!("Limit resets  \u{00b7}  {resets}"));
        gap(ui);

        modal::label(ui, t, &format!("Name for {}  \u{00b7}  shown on cards and in the top bar", f.account));
        let hint = format!("Like Work or Personal. Empty: {}", f.account);
        let label = f.names.entry(f.account.clone()).or_default();
        modal::line(ui, t, field_id(NAME_ROW), label, &hint, false, at(NAME_ROW));
        gap(ui);

        modal::label(ui, t, "Permission mode");
        let mode = if f.mode.is_empty() { "default" } else { f.mode.as_str() };
        if picker(ui, t, f.row == MODE_ROW, mode, true, mode_note(&f.mode)) {
            clicked = Some(MODE_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Model");
        let (model, note) = if f.model.is_empty() {
            ("default".to_string(), "Claude Code's default for the login".to_string())
        } else {
            (crate::format::model_name(&model_id), format!("--model {} for each turn", f.model))
        };
        if picker(ui, t, f.row == MODEL_ROW, &model, true, &note) {
            clicked = Some(MODEL_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Effort");
        let effort = if f.effort.is_empty() { "default" } else { f.effort.as_str() };
        let note = if f.effort.is_empty() { "the login's own setting for the model" } else { "--effort for each turn" };
        if picker(ui, t, f.row == EFFORT_ROW, effort, true, note) {
            clicked = Some(EFFORT_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Claude Code program");
        let hint = "Empty: claude on your PATH";
        modal::line(ui, t, field_id(PROGRAM_ROW), &mut f.claude, hint, true, at(PROGRAM_ROW));
        gap(ui);

        modal::label(ui, t, "Clean up done tasks");
        let (days, note) = match f.cleanup_days {
            0 => ("never".to_string(), "Done cards stay until you archive them".to_string()),
            d => (
                format!("after {d} day{}", if d == 1 { "" } else { "s" }),
                "Dispatch stops dev servers, removes merged worktrees, old Rust builds and /tmp files, then the card goes".to_string(),
            ),
        };
        if picker(ui, t, f.row == CLEANUP_ROW, &days, false, &note) {
            clicked = Some(CLEANUP_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Set Soroi issues to Done");
        let (value, note) = if f.close_tickets {
            ("on", "a card marked done sets its ticket to Done when all of it is finished (short Haiku turn), else the card stays")
        } else {
            ("off", "Dispatch leaves your issues alone")
        };
        if picker(ui, t, f.row == TICKETS_ROW, value, false, note) {
            clicked = Some(TICKETS_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Theme");
        let (name, note) = match f.theme {
            Choice::System => ("System", "follows your desktop's light or dark setting"),
            Choice::Fixed(p) => (p.label(), "the same in light and dark desktops"),
        };
        if picker(ui, t, f.row == THEME_ROW, name, false, note) {
            clicked = Some(THEME_ROW);
        }
        gap(ui);

        modal::label(ui, t, "Send crash reports");
        let (value, note) = if f.crash_reports {
            ("on", "after a crash, the next start sends it to the Soroi team")
        } else {
            ("off", "nothing is sent by itself")
        };
        if picker(ui, t, f.row == CRASH_ROW, value, false, note) {
            clicked = Some(CRASH_ROW);
        }
        gap(ui);
        report = soroi_desktop_report::bug_row(ui, t, ui.available_width());

        modal::error(ui, t, f.error.as_deref());
        modal::hints(ui, t, &[("Enter", "Save"), ("Tab", "Next"), ("\u{2190} \u{2192}", "Change"), ("Esc", "Cancel")]);
    });
    if let Some(row) = clicked {
        f.row = row;
        ctx.memory_mut(|m| m.stop_text_input());
        app.cycle_setting(1);
    }
    // Saves the form first, so the edits are not lost when the dialog takes over.
    if report {
        app.submit_settings();
        if app.settings_form.is_none() {
            app.bug.open();
        }
    }
}
