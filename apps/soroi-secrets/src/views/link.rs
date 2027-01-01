//! The Soroi connect steps, in Settings and on the welcome screen.

use eframe::egui::{self, Id, Key, Ui};

use crate::app::App;
use crate::cloud::Status;
use crate::connect::Link;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

const WIDTH: f32 = 360.0;

/// The current connect step. Returns false when no step is running.
pub fn steps(ui: &mut Ui, t: &Theme, app: &mut App) -> bool {
    let ctx = ui.ctx().clone();
    let has_vault = app.session.is_some();
    let mut cancel = false;
    let mut go = false;
    match &mut app.link {
        Link::Idle => return false,
        Link::Browser { pending, .. } => {
            parts::small(ui, t, "Finish in the browser. This window waits.");
            let url = pending.url.clone();
            ui.horizontal(|ui| {
                if parts::button(ui, t, "Open again", Btn::Secondary, Some(Icon::Globe)).clicked() {
                    crate::signin::open_url(&url);
                }
                cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked();
            });
        }
        Link::Looking(_) => spinner(ui, t, "Looking up your account…"),
        Link::Upload {
            conn,
            user_id,
            password,
        } => {
            if !has_vault {
                parts::small(
                    ui,
                    t,
                    &format!(
                        "{} has no Secrets account yet. Create a vault and it goes to Soroi, encrypted.",
                        conn.email
                    ),
                );
                cancel = parts::button(ui, t, "Use another Soroi user", Btn::Ghost, None).clicked();
            } else {
                let new_kit = app
                    .session
                    .as_ref()
                    .is_some_and(|s| s.account.account_id != *user_id);
                parts::small(
                    ui,
                    t,
                    &format!(
                        "{} has no Secrets account yet. This vault goes up, encrypted on this computer first.",
                        conn.email
                    ),
                );
                if new_kit {
                    parts::small(
                        ui,
                        t,
                        "Your account takes your Soroi user id, so you get a new recovery kit. The old recovery code stops working. Your secret key stays.",
                    );
                }
                let r = parts::input(
                    ui,
                    t,
                    Id::unique("link-upload-pw"),
                    password,
                    "Master password",
                    true,
                    WIDTH,
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    go = parts::button(ui, t, "Upload", Btn::Primary, None).clicked() || enter;
                    cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked();
                });
                go &= !password.is_empty() && app.work.is_none();
            }
        }
        Link::Join {
            conn,
            password,
            secret,
            ..
        } => {
            parts::small(
                ui,
                t,
                &format!(
                    "{} has a Secrets account. Sign in with its secret key and master password.",
                    conn.email
                ),
            );
            if has_vault {
                parts::small(
                    ui,
                    t,
                    "The items here move into its Personal vault. A backup file of them is saved first.",
                );
            }
            parts::input_sized(
                ui,
                t,
                Id::unique("link-join-sk"),
                secret,
                "Secret key A1-…",
                false,
                WIDTH,
                W::Mono,
            );
            let r = parts::input(
                ui,
                t,
                Id::unique("link-join-pw"),
                password,
                "Master password",
                true,
                WIDTH,
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                go = parts::button(ui, t, "Sign in", Btn::Primary, None).clicked() || enter;
                cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked();
            });
            go &= !password.is_empty() && !secret.is_empty() && app.work.is_none();
        }
    }
    if app.busy() {
        spinner(ui, t, "Working with Soroi…");
    }
    if cancel {
        app.link = Link::Idle;
    } else if go {
        match app.link {
            Link::Upload { .. } => app.upload(&ctx),
            Link::Join { .. } => app.join(&ctx),
            _ => {}
        }
    }
    true
}

fn spinner(ui: &mut Ui, t: &Theme, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        parts::small(ui, t, text);
    });
}

/// The Soroi section of Settings.
pub fn settings(ui: &mut Ui, t: &Theme, app: &mut App) {
    if steps(ui, t, app) {
        return;
    }
    let ctx = ui.ctx().clone();
    let local = app.session.as_ref().is_none_or(|s| s.account.local);
    let Some(conn) = app.cloud.conn.clone() else {
        parts::small(
            ui,
            t,
            if local {
                "Saved on this computer only. Connect to sync with the web app, your phone and your team. Items are encrypted here; Soroi only stores the encrypted copy."
            } else {
                "Not connected. Your items stay on this computer until you connect again."
            },
        );
        if parts::button(ui, t, "Connect to Soroi", Btn::Primary, Some(Icon::Globe)).clicked() {
            app.connect(&ctx);
        }
        return;
    };
    parts::small(
        ui,
        t,
        &format!("Signed in as {} in {}.", conn.email, conn.workspace),
    );
    if local {
        parts::small(ui, t, "This vault is not on Soroi yet.");
        if parts::button(ui, t, "Upload this vault", Btn::Primary, None).clicked() {
            app.look_up(&ctx, conn);
        }
    } else {
        let line = match &app.cloud.status {
            Status::Syncing => "Syncing…".to_string(),
            Status::Offline(e) => format!("Offline: {e}. Changes wait here and go up later."),
            Status::SignedOut(e) => format!("Signed out: {e}"),
            Status::Idle => match app.cloud.last_sync {
                Some(at) => format!("Synced at {}.", at.format("%H:%M")),
                None => "Not synced yet.".into(),
            },
        };
        parts::small(ui, t, &line);
        let waiting = app.session.as_ref().map_or(0, |s| s.unsynced_count());
        if waiting > 0 {
            parts::small(ui, t, &format!("{waiting} change(s) wait for the server."));
        }
        match &app.relay.problem {
            Some(e) => parts::small(ui, t, &format!("AI agents: stopped. {e}")),
            None if app.relay.running() => parts::small(
                ui,
                t,
                "AI agents can find and change items through Soroi while this window is open and unlocked. Values stay here; trash and undo ask you first.",
            ),
            None => {}
        }
        for n in &app.cloud.notes {
            ui.label(
                egui::RichText::new(n)
                    .color(t.gold)
                    .font(crate::theme::font(W::Medium, 12.0)),
            );
        }
    }
    ui.horizontal(|ui| {
        if matches!(app.cloud.status, Status::SignedOut(_)) {
            if parts::button(ui, t, "Sign in again", Btn::Primary, Some(Icon::Globe)).clicked() {
                app.connect(&ctx);
            }
        } else if !local
            && ui
                .add_enabled_ui(!app.cloud.busy(), |ui| {
                    parts::button(ui, t, "Sync now", Btn::Secondary, None)
                })
                .inner
                .clicked()
        {
            app.cloud.soon();
        }
        if parts::button(ui, t, "Disconnect", Btn::Ghost, None).clicked() {
            app.disconnect(&ctx);
        }
    });
}
