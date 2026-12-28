use eframe::egui::{self, Align, Id, Key, Layout, Margin, Modifiers, Sense, Ui, vec2};

use super::field;
use crate::actions::Action;
use crate::app::{App, Modal, hidden_security};
use crate::model::Security;
use crate::share::{self, Auth};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

enum Res {
    Keep,
    Close,
    Run(Action),
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(modal) = &mut app.modal else { return };
    let mut res = Res::Keep;
    let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let shown = egui::Modal::new(Id::unique("modal"))
        .backdrop_color(t.shade(110))
        .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(22)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(layout::dialog_width(ctx, 400.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            res = match modal {
                Modal::Password { action, title, password, show, error } => password_body(ui, t, action, title, password, show, error.as_deref(), enter),
                Modal::JoinHidden { ssid, password, show, open } => hidden_body(ui, t, ssid, password, show, open, enter),
                Modal::Forget { uuid, name } => forget_body(ui, t, uuid, name, enter),
                Modal::Share { ssid, auth, hidden, password, .. } => share_body(ui, t, ssid, *auth, *hidden, password.as_deref(), enter),
            };
        });
    if shown.should_close() {
        res = Res::Close;
    }
    match res {
        Res::Keep => {}
        Res::Close => app.modal = None,
        Res::Run(a) => {
            app.modal = None;
            app.act(ctx, a);
        }
    }
}

fn heading(ui: &mut Ui, t: &Theme, title: &str, body: &str) {
    ui.label(egui::RichText::new(title).font(font(W::SemiBold, 16.0)).color(t.text));
    ui.label(egui::RichText::new(body).font(font(W::Medium, 13.0)).color(t.subtle));
    ui.add_space(8.0);
}

fn buttons(ui: &mut Ui, t: &Theme, action: &str, kind: Btn, can: bool) -> (bool, bool) {
    let mut run = false;
    let mut cancel = false;
    ui.add_space(12.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_enabled_ui(can, |ui| {
            if parts::button(ui, t, action, kind, None, Some("Enter")).clicked() {
                run = true;
            }
        });
        if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
            cancel = true;
        }
    });
    (run, cancel)
}

/// A password field with a show button at its right end.
fn password_field(ui: &mut Ui, t: &Theme, id: &str, text: &mut String, show: &mut bool, focus: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let id = Id::unique(id);
    let resp = field(ui, t, r, id, text, "Password", Some(Icon::Lock), !*show);
    if focus && !resp.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
        resp.request_focus();
    }
    let slot = egui::Rect::from_center_size(egui::pos2(r.max.x - 19.0, r.center().y), vec2(24.0, 24.0));
    let eye = ui.interact(slot, id.with("eye"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if eye.hovered() {
        p.rect_filled(slot, egui::CornerRadius::same(5), t.overlay);
    }
    parts::icon(p, slot.center(), if *show { Icon::EyeOff } else { Icon::Eye }, 14.0, if eye.hovered() { t.text } else { t.subtle });
    if eye.on_hover_text(if *show { "Hide" } else { "Show" }).clicked() {
        *show = !*show;
    }
}

fn error_line(ui: &mut Ui, t: &Theme, error: Option<&str>) {
    if let Some(e) = error {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(e).font(font(W::Medium, 12.0)).color(t.love));
    }
}

#[allow(clippy::too_many_arguments)]
fn password_body(ui: &mut Ui, t: &Theme, action: &Action, title: &str, password: &mut String, show: &mut bool, error: Option<&str>, enter: bool) -> Res {
    let wep = matches!(action, Action::Join { security: Security::Wep, .. });
    let body = if error.is_some() { "The password did not work. Try again." } else { if cfg!(target_os = "macos") {
        "Enter the network password. macOS saves it in the Keychain."
    } else {
        "Enter the network password. NetworkManager saves it for next time."
    } };
    heading(ui, t, &format!("Join {title}"), body);
    password_field(ui, t, "password", password, show, true);
    error_line(ui, t, error);
    // WPA passwords have at least 8 characters. WEP keys are shorter.
    let can = if wep { !password.is_empty() } else { password.chars().count() >= 8 };
    let (run, cancel) = buttons(ui, t, "Join", Btn::Primary, can);
    if cancel {
        return Res::Close;
    }
    if !(run || (enter && can)) {
        return Res::Keep;
    }
    let pw = std::mem::take(password);
    Res::Run(match action.clone() {
        Action::Join { ssid, security, hidden, .. } => Action::Join { ssid, security, password: Some(pw), hidden },
        Action::ActivateWithPassword { uuid, name, wep, .. } => Action::ActivateWithPassword { uuid, name, password: pw, wep },
        other => other,
    })
}

fn hidden_body(ui: &mut Ui, t: &Theme, ssid: &mut String, password: &mut String, show: &mut bool, open: &mut bool, enter: bool) -> Res {
    heading(ui, t, "Join a hidden network", "Hidden networks do not show their name. Type it exactly, with the same capital letters.");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let id = Id::unique("hidden-ssid");
    let resp = field(ui, t, r, id, ssid, "Network name", Some(Icon::Wifi), false);
    if ui.ctx().memory(|m| m.focused().is_none()) {
        resp.request_focus();
    }
    ui.add_space(4.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
        ui.label(egui::RichText::new("Needs a password").font(font(W::Medium, 13.0)).color(t.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::switch(ui, t, !*open, true).clicked() {
                *open = !*open;
            }
        });
    });
    if !*open {
        password_field(ui, t, "hidden-password", password, show, false);
    }
    let can = !ssid.trim().is_empty() && (*open || password.chars().count() >= 8);
    let (run, cancel) = buttons(ui, t, "Join", Btn::Primary, can);
    if cancel {
        return Res::Close;
    }
    if !(run || (enter && can)) {
        return Res::Keep;
    }
    Res::Run(Action::Join {
        ssid: ssid.trim().to_string(),
        security: hidden_security(*open),
        password: (!*open).then(|| std::mem::take(password)),
        hidden: true,
    })
}

fn forget_body(ui: &mut Ui, t: &Theme, uuid: &str, name: &str, enter: bool) -> Res {
    heading(
        ui,
        t,
        &format!("Forget {name}?"),
        "Deletes the saved profile and its password. If it is connected now, it disconnects. You can join again later.",
    );
    let (run, cancel) = buttons(ui, t, "Forget", Btn::Danger, true);
    if cancel {
        return Res::Close;
    }
    if run || enter {
        return Res::Run(Action::Forget { uuid: uuid.to_string(), name: name.to_string() });
    }
    Res::Keep
}

fn share_body(ui: &mut Ui, t: &Theme, ssid: &str, auth: Auth, hidden: bool, password: Option<&str>, enter: bool) -> Res {
    heading(ui, t, &format!("Share {ssid}"), "Point the phone camera at the code. The phone offers to join the network.");
    let side = 232.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
    let tile = egui::Rect::from_center_size(r.center(), vec2(side, side));
    let p = ui.painter();
    match password {
        None => {
            parts::spinner(p, tile.center(), 10.0, t.iris, ui.input(|i| i.time));
            ui.ctx().request_repaint();
        }
        Some("") if auth.needs_password() => {
            p.rect_filled(tile, egui::CornerRadius::same(10), t.overlay);
            let msg = "No password is saved for this network,\nso a code cannot hold it.";
            parts::text(p, tile.center(), egui::Align2::CENTER_CENTER, msg, W::Medium, 12.0, t.subtle);
        }
        Some(pw) => qr(p, tile, &share::payload(ssid, auth, pw, hidden)),
    }
    ui.add_space(6.0);
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(pw).font(font(W::MonoMedium, 13.0)).color(t.text));
        });
    }
    if hidden {
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("Hidden network: the phone looks for it by name.").font(font(W::Medium, 12.0)).color(t.muted));
        });
    }
    ui.add_space(12.0);
    let mut close = false;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
        if parts::button(ui, t, "Done", Btn::Secondary, None, Some("Esc")).clicked() {
            close = true;
        }
    });
    if close || enter { Res::Close } else { Res::Keep }
}

/// Black modules on white with a quiet zone, whatever the theme. Cameras read dark on light best.
fn qr(p: &egui::Painter, tile: egui::Rect, text: &str) {
    let Some((n, dark)) = share::modules(text) else { return };
    let quiet = 3;
    let cell = (tile.width() / (n + 2 * quiet) as f32).floor();
    let size = cell * (n + 2 * quiet) as f32;
    let area = egui::Rect::from_center_size(tile.center(), vec2(size, size));
    p.rect_filled(area, egui::CornerRadius::same(10), egui::Color32::WHITE);
    let origin = area.min + vec2(cell, cell) * quiet as f32;
    for (i, _) in dark.iter().enumerate().filter(|(_, d)| **d) {
        let at = origin + vec2((i % n) as f32, (i / n) as f32) * cell;
        p.rect_filled(egui::Rect::from_min_size(at, vec2(cell, cell)), 0.0, egui::Color32::BLACK);
    }
}
