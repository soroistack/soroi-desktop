use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Sense, Stroke, Ui, pos2, vec2};

use crate::app::{App, SyncStatus};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W};
use crate::views::{caption, dialog, sync_line, wrapped};

fn theme_chip(ui: &mut Ui, t: &Theme, label: &str, swatch: &Theme, on: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.22) } else if resp.hovered() { t.hl_med } else { t.base };
    p.rect_filled(rect, CornerRadius::same(7), fill);
    for (i, c) in [swatch.base, swatch.iris, swatch.foam].into_iter().enumerate() {
        p.circle(pos2(rect.min.x + 12.0 + i as f32 * 9.0, rect.center().y), 4.5, c, Stroke::new(1.0, t.hl_med));
    }
    parts::text(p, pos2(rect.min.x + 40.0, rect.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.0, if on { t.text } else { t.subtle });
    resp.clicked()
}

/// Settings: theme and the Soroi account.
pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let mut theme = None;
    let mut sync_now = false;
    let mut sign_out = false;
    let mut done = false;
    let sys = app.system_palette(ctx);
    let confirm_id = egui::Id::unique("confirm-sign-out");
    let mut confirm = ctx.memory(|m| m.data.get_temp::<bool>(confirm_id)).unwrap_or(false);
    let close = dialog(ctx, t, "settings", 460.0, |ui, inner| {
        let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Settings", W::SemiBold, 20.0, t.text);
        ui.add_space(4.0);
        caption(ui, t, "Theme");
        let chip_w = (inner - 8.0) / 2.0;
        let choices: Vec<(String, Theme, Choice)> = std::iter::once(("System".to_string(), sys.theme(), Choice::System))
            .chain(Palette::ALL.into_iter().map(|p| (p.label().to_string(), p.theme(), Choice::Fixed(p))))
            .collect();
        for pair in choices.chunks(2) {
            ui.horizontal(|ui| {
                for (label, swatch, choice) in pair {
                    if theme_chip(ui, t, label, swatch, app.settings.theme == *choice, chip_w) {
                        theme = Some(*choice);
                    }
                }
            });
        }
        ui.add_space(10.0);
        caption(ui, t, "Soroi account");
        if let Some(a) = &app.account {
            let workspace = if a.workspace.is_empty() { "your workspace" } else { a.workspace.as_str() };
            wrapped(ui, t, &format!("Signed in to {workspace} as {}.", a.email), W::Medium, 13.0, t.text);
            let color = match app.sync_status {
                SyncStatus::Failed(_) => t.readable(t.love, t.surface),
                SyncStatus::Offline(_) => t.readable(t.gold, t.surface),
                _ => t.muted,
            };
            wrapped(ui, t, &sync_line(app), W::Medium, 12.5, color);
            wrapped(ui, t, &a.server, W::Mono, 12.0, t.muted);
            if let Some(dir) = crate::store::default_dir() {
                wrapped(ui, t, &format!("Local copy: {}", dir.join("state.json").display()), W::Mono, 11.5, t.muted);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                sync_now = parts::button(ui, t, "Sync now", Btn::Secondary, Some(Icon::Refresh), Some("F5")).clicked();
                if confirm {
                    sign_out = parts::button(ui, t, "Sign out and drop them", Btn::Secondary, None, None).clicked();
                    if parts::button(ui, t, "Keep them", Btn::Ghost, None, None).clicked() {
                        confirm = false;
                    }
                } else if parts::button(ui, t, "Sign out", Btn::Ghost, None, None).clicked() {
                    if app.waiting() > 0 {
                        confirm = true;
                    } else {
                        sign_out = true;
                    }
                }
            });
            if confirm {
                let n = app.waiting();
                let what = if n == 1 { "1 change has".to_string() } else { format!("{n} changes have") };
                wrapped(ui, t, &format!("{what} not reached the web app yet. Signing out drops them."), W::Medium, 12.5, t.readable(t.love, t.surface));
            }
        } else if app.demo {
            wrapped(ui, t, "This is the demo. Start Split without --demo to sign in.", W::Regular, 13.0, t.text);
        }
        ui.add_space(8.0);
        done = parts::button(ui, t, "Done", Btn::Primary, None, None).clicked();
    });
    ctx.memory_mut(|m| m.data.insert_temp(confirm_id, confirm && !sign_out));
    if let Some(c) = theme {
        app.settings.theme = c;
        app.settings.save();
    }
    if sync_now {
        app.sync_now();
    }
    if sign_out {
        app.sign_out();
    } else if close || done {
        app.settings_open = false;
    }
}
