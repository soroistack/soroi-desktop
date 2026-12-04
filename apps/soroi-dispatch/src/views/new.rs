use eframe::egui::{self, Align2, CornerRadius, Id, Sense, Stroke, StrokeKind, pos2, vec2};

use super::modal;
use crate::app::App;
use crate::format;
use crate::theme::parts;
use crate::theme::{Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let folder = format::tilde(&app.settings.folder_path());
    let accounts = app.accounts.clone();
    let Some(f) = &mut app.new else { return };
    modal::show(ctx, t, "new-task", 640.0, |ui| {
        let note = format!("Claude Code starts in {folder} and works until it needs you.");
        modal::heading(ui, t, "New task", &note);
        let focus = std::mem::take(&mut f.focus);
        let hint = "Like you would ask Claude Code. The first line becomes the card title.";
        modal::area(ui, t, Id::unique("dispatch-new-prompt"), &mut f.prompt, hint, 180.0, focus);
        if accounts.len() > 1 {
            ui.add_space(10.0);
            // One chip per Claude login. Tab or a click picks one.
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            let p = ui.painter().with_clip_rect(row);
            let lr = parts::text(&p, row.left_center(), Align2::LEFT_CENTER, "Run on", W::Medium, 12.0, t.subtle);
            let mut x = lr.max.x + 10.0;
            for a in &accounts {
                let on = a.name == f.account;
                let label = if on && !a.email.is_empty() {
                    format!("{}  {}", a.shown(), a.email)
                } else {
                    a.shown().to_string()
                };
                let w = parts::text_size(&p, &label, W::MonoMedium, 12.0).x + 20.0;
                let r = egui::Rect::from_min_size(pos2(x, row.min.y + 2.0), vec2(w, 26.0));
                let resp = ui.interact(r, Id::unique(("new-login", &a.name)), Sense::click());
                let fill = if on { Theme::tint(t.iris, 0.16) } else { t.surface };
                let stroke = if on { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
                p.rect(r, CornerRadius::same(7), fill, stroke, StrokeKind::Inside);
                let c = if on { t.text } else { t.subtle };
                parts::text(
                    &p,
                    pos2(r.min.x + 10.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &label,
                    W::MonoMedium,
                    12.0,
                    c,
                );
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    f.account = a.name.clone();
                }
                x = r.max.x + 8.0;
            }
        }
        modal::error(ui, t, f.error.as_deref());
        let mut keys = vec![("Enter", "Start"), ("Shift Enter", "New line"), ("Ctrl S", "Save to Todo")];
        if accounts.len() > 1 {
            keys.push(("Tab", "Other login"));
        }
        keys.push(("Esc", "Cancel"));
        modal::hints(ui, t, &keys);
    });
}
