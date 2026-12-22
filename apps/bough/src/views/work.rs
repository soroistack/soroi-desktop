use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Id, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::detail::FILE_H;
use super::{at, field_fill, file_row, row_fill};
use crate::actions::{self, Act};
use crate::app::{App, FileKey};
use crate::keys::MESSAGE_ID;
use crate::repo::{Change, Kind, Pending};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const BOX_H: f32 = 170.0;

enum Do {
    Open(FileKey),
    Toggle(String, bool),
    All(bool),
}

/// The uncommitted changes: conflicts, changed and staged files, and the commit box under them.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let area = ui.max_rect();
    let pending = app.repo.as_ref().and_then(|r| r.state.pending.clone());
    // A low window keeps room for the files over the message.
    let box_h = if pending.is_some() { BOX_H } else { BOX_H.min(area.height() * 0.6) };
    let list = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - box_h));
    let mut todo = None;
    at(ui, list, "files", |ui| {
        ScrollArea::vertical().id_salt("work").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(12.0);
            let [conflicts, changed, staged] = app.work_files();
            if conflicts.is_empty() && changed.is_empty() && staged.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), 80.0), Sense::hover());
                let line = "Everything is committed";
                parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, line, W::Medium, 13.0, t.muted);
            }
            if !conflicts.is_empty() {
                section(ui, t, app, "Conflicts", &conflicts, false, None, &mut todo);
            }
            if !changed.is_empty() {
                section(ui, t, app, "Changed", &changed, false, Some("Stage all"), &mut todo);
            }
            if !staged.is_empty() {
                section(ui, t, app, "Staged", &staged, true, Some("Unstage all"), &mut todo);
            }
            ui.add_space(12.0);
        });
    });
    app.reveal &= app.open.is_none();
    match todo {
        Some(Do::Open(k)) => app.open_file(k),
        Some(Do::Toggle(p, staged)) => app.toggle_file(&p, staged),
        Some(Do::All(staged)) => app.toggle_all(staged),
        None => {}
    }
    let foot = Rect::from_min_max(pos2(area.min.x + 16.0, list.max.y), area.max - vec2(16.0, 16.0));
    match pending {
        Some(p) => in_progress(ui, t, app, foot, &p),
        None => commit_box(ui, t, app, foot),
    }
}

#[allow(clippy::too_many_arguments)]
fn section(
    ui: &mut Ui,
    t: &Theme,
    app: &App,
    name: &str,
    files: &[(&Change, Kind)],
    staged: bool,
    all: Option<&str>,
    todo: &mut Option<Do>,
) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let left = pos2(r.min.x + 20.0, r.center().y);
    let nr = parts::text(ui.painter(), left, Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    let n = files.len().to_string();
    let count_at = pos2(nr.max.x + 7.0, left.y);
    parts::text(ui.painter(), count_at, Align2::LEFT_CENTER, &n, W::Medium, 12.0, t.muted);
    if let Some(label) = all {
        let size = parts::text_size(ui.painter(), label, W::SemiBold, 12.0);
        let b = Rect::from_min_max(pos2(r.max.x - 32.0 - size.x, r.min.y + 4.0), pos2(r.max.x - 12.0, r.max.y - 4.0));
        let resp = ui.interact(b, ui.scope_id().with(("all", staged)), Sense::click());
        row_fill(ui, t, b, &resp, false);
        let c = t.readable(t.iris, t.surface);
        parts::text(ui.painter(), b.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.0, c);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *todo = Some(Do::All(staged));
        }
    }
    let open = app.open.as_ref().map(|o| &o.key);
    let (list, _) = ui.allocate_exact_size(vec2(w, files.len() as f32 * FILE_H), Sense::hover());
    let clip = ui.clip_rect();
    for (i, (c, kind)) in files.iter().enumerate() {
        let min = pos2(list.min.x + 8.0, list.min.y + i as f32 * FILE_H);
        let row = Rect::from_min_size(min, vec2(w - 16.0, FILE_H));
        let on = matches!(open, Some(FileKey::Work { path, staged: s }) if *path == c.path && *s == staged);
        if on && app.reveal {
            ui.scroll_to_rect(row.expand2(vec2(0.0, FILE_H)), None);
        }
        if !clip.intersects(row) {
            continue;
        }
        let id = ui.scope_id().with(("work", &c.path, staged));
        let resp = ui.interact(row, id, Sense::click());
        row_fill(ui, t, row.shrink2(vec2(0.0, 0.5)), &resp, on);
        file_row(ui, t, row, &c.path, c.orig.as_deref().filter(|_| staged), *kind, None, 26.0);
        let b = Rect::from_center_size(pos2(row.max.x - 18.0, row.center().y), vec2(22.0, 22.0));
        let (ic, tip) = match (staged, kind) {
            (true, _) => (Icon::Minus, "Unstage"),
            (_, Kind::Conflict) => (Icon::Check, "Mark as solved"),
            _ => (Icon::Plus, "Stage"),
        };
        let act = at(ui, b, id.with("act"), |ui| parts::icon_button(ui, t, ic, 22.0));
        if act.on_hover_text(format!("{tip} (Space)")).clicked() {
            *todo = Some(Do::Toggle(c.path.clone(), staged));
        } else if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *todo = Some(Do::Open(FileKey::Work { path: c.path.clone(), staged }));
        }
    }
    ui.add_space(10.0);
}

fn commit_box(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let id = Id::unique(MESSAGE_ID);
    let text = Rect::from_min_max(r.min + vec2(0.0, 8.0), pos2(r.max.x, r.max.y - 42.0));
    ui.painter().rect_filled(text, CornerRadius::same(8), field_fill(ui, t, id));
    if ui.interact(text, id.with("box"), Sense::click()).clicked() {
        app.focus_message = true;
    }
    let inner = Rect::from_min_max(text.min + vec2(12.0, 10.0), text.max - vec2(6.0, 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt("message").auto_shrink([false, false]).show(ui, |ui| {
            let edit = TextEdit::multiline(&mut app.message)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .hint_text(RichText::new("Commit message").font(font(W::Medium, 13.0)).color(t.muted))
                .font(font(W::Medium, 13.0))
                .text_color(t.text)
                .desired_rows(3)
                .desired_width(ui.available_width() - 8.0);
            let resp = ui.add(edit);
            if std::mem::take(&mut app.focus_message) {
                resp.request_focus();
            }
        });
    });
    let staged = app.work_files()[2].len();
    let row = Rect::from_min_max(pos2(r.min.x, r.max.y - 32.0), r.max);
    at(ui, row, "commit", |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ready = staged > 0 && !app.message.trim().is_empty() && app.busy.is_none();
            let kind = if ready { Btn::Primary } else { Btn::Secondary };
            if parts::button(ui, t, "Commit", kind, Some(Icon::Check), Some("Ctrl Enter")).clicked() {
                app.commit();
            }
        });
    });
    let note = match (staged, app.repo.as_ref().and_then(|r| r.state.branch.as_deref())) {
        (0, _) => "Nothing is staged".to_string(),
        (n, Some(b)) => format!("{} to {b}", super::toolbar::files_word(n)),
        (n, None) => format!("{}, on no branch", super::toolbar::files_word(n)),
    };
    parts::cut(ui.painter(), row.left_center(), &note, W::Medium, 12.0, t.muted, row.width() - 150.0);
}

/// Takes the place of the commit box while a merge, rebase or cherry-pick waits.
fn in_progress(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect, p: &Pending) {
    let left = app.work_files()[0].len();
    let name = match p {
        Pending::Rebase { branch, step } if !branch.is_empty() => format!("Rebase of {branch}, step {step}"),
        _ => format!("{} in progress", actions::name(p)),
    };
    let text = if left > 0 {
        let n = super::toolbar::files_word(left);
        format!("Fix the conflicts in {n} in your editor, then stage them here. Or go back to how it was before.")
    } else {
        "No conflicts are left. Stage what belongs to it and continue.".into()
    };
    let paint = ui.painter().clone();
    let c = t.readable(t.gold, t.surface);
    parts::cut(&paint, pos2(r.min.x + 4.0, r.min.y + 24.0), &name, W::SemiBold, 13.5, c, r.width() - 8.0);
    let g = parts::wrapped(&paint, &text, W::Medium, 12.5, t.subtle, r.width() - 8.0, 4);
    paint.galley(pos2(r.min.x + 4.0, r.min.y + 42.0), g, t.subtle);
    let row = Rect::from_min_max(pos2(r.min.x, r.max.y - 32.0), r.max);
    at(ui, row, "pending", |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let kind = if left == 0 { Btn::Primary } else { Btn::Secondary };
            if parts::button(ui, t, "Continue", kind, Some(Icon::Check), None).clicked() {
                if left == 0 {
                    app.run(Act::Continue(p.clone()));
                } else {
                    app.toast(false, "There are conflicts", "Fix and stage those files first");
                }
            }
            if parts::button(ui, t, "Go back", Btn::Secondary, None, None).clicked() {
                app.ask_abort(p);
            }
        });
    });
}
