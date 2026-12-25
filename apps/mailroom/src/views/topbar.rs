use eframe::egui::{Align, Align2, CornerRadius, CursorIcon, Layout, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::format::count;
use crate::server::Listen;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let unread = app.unread();
    let mut sub = count(app.mails.len(), "mail");
    if unread > 0 {
        sub.push_str(&format!(" \u{00b7} {unread} unread"));
    }
    let narrow = ui.available_width() < 700.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        layout::title(ui, t, "Mailroom", &sub, if narrow { 190.0 } else { 550.0 });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if !app.mails.is_empty() {
                let (label, kind) = if app.is_armed() {
                    (format!("Delete {}", count(app.mails.len(), "mail")), Btn::Danger)
                } else {
                    ("Delete all".to_string(), Btn::Secondary)
                };
                if parts::button(ui, t, &label, kind, Some(Icon::Trash), None)
                    .on_hover_text("Deletes every caught mail. Click twice.")
                    .clicked()
                {
                    app.delete_all();
                }
            }
            if !narrow {
                ui.add_space(4.0);
                status(ui, t, app);
                ui.add_space(14.0);
                background(ui, t, app);
            }
        });
    });
    if narrow {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            status(ui, t, app);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| background(ui, t, app));
        });
    }
}

/// Where mail is caught, as a dot and the address. A taken port gets a "Try again" button.
fn status(ui: &mut Ui, t: &Theme, app: &mut App) {
    let s = app.settings.clone();
    let (ok, label, tip) = match &app.smtp {
        Listen::Ours(a) => (true, format!("SMTP {a}"), api_tip(&app.http, "Apps send mail here.")),
        Listen::Shared(a) => (
            true,
            format!("SMTP {a}"),
            api_tip(
                &app.http,
                "Another Mailroom (often mailroom --serve) catches mail here. This window shows it too.",
            ),
        ),
        Listen::Taken(a) => (
            false,
            format!("Port {} is taken", s.smtp_port()),
            format!("Another program uses {a}. It is often Mailpit. Stop it, then try again."),
        ),
        Listen::Failed(e) => (false, "SMTP is off".into(), e.clone()),
        Listen::Off => (false, "SMTP is off".into(), String::new()),
    };
    if !ok && !app.demo && parts::button(ui, t, "Try again", Btn::Secondary, None, None).clicked() {
        let ctx = ui.ctx().clone();
        app.listen(&ctx);
    }
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, &label, W::MonoMedium, 12.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 36.0, 29.0), Sense::click());
    let c = if ok { t.foam } else { t.love };
    p.rect_filled(r, CornerRadius::same(8), if resp.hovered() { t.overlay } else { t.surface });
    p.circle_filled(pos2(r.min.x + 15.0, r.center().y), 4.0, c);
    let tc = if ok { t.text } else { t.readable(t.love, t.surface) };
    parts::text(&p, pos2(r.min.x + 26.0, r.center().y), Align2::LEFT_CENTER, &label, W::MonoMedium, 12.0, tc);
    let url = s.smtp_url();
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{tip}\nClick to copy:\n{url}"));
    if resp.clicked() {
        let ctx = ui.ctx().clone();
        app.copied(&ctx, &url, "the mail server URL");
    }
}

fn api_tip(http: &Listen, head: &str) -> String {
    match http {
        Listen::Ours(a) | Listen::Shared(a) => format!("{head}\nMailpit API on http://{a}/api/v1/"),
        Listen::Taken(a) => format!("{head}\nThe API port {a} is taken."),
        _ => head.to_string(),
    }
}

fn background(ui: &mut Ui, t: &Theme, app: &mut App) {
    let on = app.background;
    let tip = if cfg!(target_os = "macos") {
        "Runs mailroom --serve as a LaunchAgent, so mail is caught after you close this window and after login."
    } else {
        "Runs mailroom --serve as a systemd user service, so mail is caught after you close this window and after login."
    };
    let label = "Keep catching when closed";
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::SemiBold, 12.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x, 24.0), Sense::click());
    ui.add_space(-2.0);
    let sw = parts::switch(ui, t, on, true).on_hover_text(tip);
    let c = if on { t.text } else { t.subtle };
    parts::text(&p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, c);
    if sw.clicked() || resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked() {
        let ctx = ui.ctx().clone();
        app.set_background(&ctx, !on);
    }
}
