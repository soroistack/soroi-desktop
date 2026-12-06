//! Screens before the vault is open: welcome, create, restore, lock, recover, and the recovery kit.

use eframe::egui::{self, Align2, Id, Key, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Done, Gate};
use crate::backup::Backup;
use crate::connect::Link;
use crate::kit;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::vault::{self, Session};

const WIDTH: f32 = 400.0;

/// A centered column with the brand on top.
pub fn column(ui: &mut Ui, t: &Theme, title: &str, sub: &str, body: impl FnOnce(&mut Ui)) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    let top = (full.center().y - 260.0).max(full.min.y + 32.0);
    let rect = egui::Rect::from_min_size(
        pos2(full.center().x - WIDTH / 2.0, top),
        vec2(WIDTH, full.max.y - top),
    );
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        let (mark, _) = ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
        parts::brand(ui.painter(), mark);
        ui.add_space(6.0);
        parts::heading(ui, t, title, 24.0);
        if !sub.is_empty() {
            parts::small(ui, t, sub);
        }
        ui.add_space(8.0);
        body(ui);
    });
}

fn error_line(ui: &mut Ui, t: &Theme, e: &Option<String>) {
    if let Some(e) = e {
        ui.label(
            egui::RichText::new(e)
                .color(t.love)
                .font(crate::theme::font(W::Medium, 12.0)),
        );
    }
}

fn busy_line(ui: &mut Ui, t: &Theme, app: &App, text: &str) {
    if app.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            parts::small(ui, t, text);
        });
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut gate = std::mem::replace(&mut app.gate, Gate::Welcome);
    let next = match &mut gate {
        Gate::Welcome => welcome(ui, t, app),
        Gate::Busy(text) => {
            column(ui, t, "Secrets", "", |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    parts::small(ui, t, text);
                });
            });
            None
        }
        Gate::Create { password, repeat } => create(ui, t, app, password, repeat),
        Gate::Restore {
            file,
            password,
            secret,
        } => restore(ui, t, app, file, password, secret),
        Gate::Lock {
            password,
            use_password,
        } => lock(ui, t, app, password, use_password),
        Gate::Recover {
            secret,
            code,
            password,
            repeat,
        } => recover(ui, t, app, secret, code, password, repeat),
        Gate::Kit {
            kit,
            saved,
            confirmed,
        } => kit_screen(ui, t, app, kit, saved, confirmed),
    };
    // A finished unlock may have set the gate meanwhile. Keep that.
    if matches!(app.gate, Gate::Welcome) {
        app.gate = next.unwrap_or(gate);
    }
}

fn welcome(ui: &mut Ui, t: &Theme, app: &mut App) -> Option<Gate> {
    let mut next = None;
    let ctx = ui.ctx().clone();
    column(
        ui,
        t,
        "Secrets",
        "Passwords, API keys and env files. Encrypted on this computer before they are saved.",
        |ui| {
            let link = &app.link;
            let signing_in = !matches!(link, Link::Idle | Link::Upload { .. });
            if !signing_in
                && parts::button(ui, t, "Create a vault", Btn::Primary, Some(Icon::Plus)).clicked()
            {
                next = Some(Gate::Create {
                    password: String::new(),
                    repeat: String::new(),
                });
            }
            if matches!(app.link, Link::Idle)
                && parts::button(
                    ui,
                    t,
                    "Restore from a backup file",
                    Btn::Secondary,
                    Some(Icon::File),
                )
                .clicked()
            {
                let file = crate::backup::newest(&crate::settings::Settings::load().backup_dir)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                next = Some(Gate::Restore {
                    file,
                    password: String::new(),
                    secret: String::new(),
                });
            }
            if !super::link::steps(ui, t, app)
                && parts::button(
                    ui,
                    t,
                    "Sign in with Soroi",
                    Btn::Secondary,
                    Some(Icon::Globe),
                )
                .clicked()
            {
                app.connect(&ctx);
            }
            ui.add_space(6.0);
            parts::small(
                ui,
                t,
                "Fills only when you ask: a shortcut, the browser button or the menu. Works without an account.",
            );
        },
    );
    next
}

fn create(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    password: &mut String,
    repeat: &mut String,
) -> Option<Gate> {
    let mut next = None;
    let ctx = ui.ctx().clone();
    column(
        ui,
        t,
        "Pick a master password",
        "You type it after a restart and every 14 days. Nobody can reset it, Soroi neither.",
        |ui| {
            let a = parts::input(
                ui,
                t,
                Id::unique("create-pw"),
                password,
                "Master password",
                true,
                WIDTH,
            );
            if a.changed() || ui.memory(|m| m.focused().is_none()) {
                a.request_focus();
            }
            let b = parts::input(
                ui,
                t,
                Id::unique("create-repeat"),
                repeat,
                "The same again",
                true,
                WIDTH,
            );
            let err = vault::check_password(password).err().or_else(|| {
                (password != repeat && !repeat.is_empty()).then(|| "The two do not match".into())
            });
            let ready = err.is_none() && password == repeat;
            if !password.is_empty() {
                error_line(
                    ui,
                    t,
                    &err.filter(|_| !repeat.is_empty() || password.chars().count() < 10),
                );
            }
            let enter = b.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                let go = ui
                    .add_enabled_ui(ready && !app.busy(), |ui| {
                        parts::button(ui, t, "Create vault", Btn::Primary, None)
                    })
                    .inner;
                if (go.clicked() || enter) && ready && !app.busy() {
                    if matches!(app.link, crate::connect::Link::Upload { .. }) {
                        app.create_and_upload(&ctx, password.clone());
                    } else {
                        let (store, pw) = (app.store.clone(), password.clone());
                        app.spawn(&ctx, move || match Session::create(store, &pw, None) {
                            Ok((s, kit)) => Done::Created(s, kit),
                            Err(e) => Done::Failed(e),
                        });
                    }
                }
                if parts::button(ui, t, "Back", Btn::Ghost, None).clicked() {
                    next = Some(Gate::Welcome);
                }
            });
            busy_line(ui, t, app, "Making your keys…");
        },
    );
    next
}

fn restore(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    file: &mut String,
    password: &mut String,
    secret: &mut String,
) -> Option<Gate> {
    let mut next = None;
    let ctx = ui.ctx().clone();
    column(
        ui,
        t,
        "Restore from a backup",
        "Backups open with the master password and the secret key from your recovery kit.",
        |ui| {
            parts::input(
                ui,
                t,
                Id::unique("restore-file"),
                file,
                "Path to secrets-backup-….json",
                false,
                WIDTH,
            );
            parts::input_sized(
                ui,
                t,
                Id::unique("restore-secret"),
                secret,
                "Secret key A1-…",
                false,
                WIDTH,
                W::Mono,
            );
            let pw = parts::input(
                ui,
                t,
                Id::unique("restore-pw"),
                password,
                "Master password",
                true,
                WIDTH,
            );
            let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                if (parts::button(ui, t, "Restore", Btn::Primary, None).clicked() || enter)
                    && !app.busy()
                {
                    let (store, f, pw, sk) = (
                        app.store.clone(),
                        file.trim().to_string(),
                        password.clone(),
                        secret.clone(),
                    );
                    app.spawn(&ctx, move || {
                        let run = || -> Result<Session, String> {
                            let (account, copy) = Backup::read(std::path::Path::new(&f))?.parts();
                            Session::restore(store, account, copy, &pw, &sk)
                        };
                        match run() {
                            Ok(s) => Done::Session(s),
                            Err(e) => Done::Failed(e),
                        }
                    });
                }
                if parts::button(ui, t, "Back", Btn::Ghost, None).clicked() {
                    next = Some(Gate::Welcome);
                }
            });
            busy_line(ui, t, app, "Opening the backup…");
        },
    );
    next
}

fn lock(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    password: &mut String,
    use_password: &mut bool,
) -> Option<Gate> {
    let mut next = None;
    let ctx = ui.ctx().clone();
    let quick = !*use_password && Session::has_quick(&app.store);
    let sub = if quick {
        "Unlocked with your master password less than 14 days ago."
    } else {
        "Type your master password."
    };
    column(ui, t, "Secrets is locked", sub, |ui| {
        if quick {
            let go = parts::button(ui, t, "Unlock", Btn::Primary, Some(Icon::Lock));
            if go.clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                match Session::unlock_quick(app.store.clone()) {
                    Some(Ok(s)) => {
                        app.session = Some(s);
                        app.gate = Gate::Lock {
                            password: String::new(),
                            use_password: false,
                        };
                    }
                    Some(Err(e)) => app.toast(false, e),
                    None => *use_password = true,
                }
            }
            if parts::button(ui, t, "Use the master password", Btn::Ghost, None).clicked() {
                *use_password = true;
            }
            return;
        }
        let pw = parts::input(
            ui,
            t,
            Id::unique("lock-pw"),
            password,
            "Master password",
            true,
            WIDTH,
        );
        if ui.memory(|m| m.focused().is_none()) {
            pw.request_focus();
        }
        let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.horizontal(|ui| {
            if (parts::button(ui, t, "Unlock", Btn::Primary, Some(Icon::Lock)).clicked() || enter)
                && !app.busy()
                && !password.is_empty()
            {
                let (store, pw) = (app.store.clone(), std::mem::take(password));
                app.spawn(&ctx, move || match Session::unlock_password(store, &pw) {
                    Ok(s) => Done::Session(s),
                    Err(e) => Done::Failed(e),
                });
            }
            if parts::button(ui, t, "Forgot it? Use the recovery kit", Btn::Ghost, None).clicked() {
                next = Some(Gate::Recover {
                    secret: String::new(),
                    code: String::new(),
                    password: String::new(),
                    repeat: String::new(),
                });
            }
        });
        busy_line(ui, t, app, "Unlocking…");
    });
    next
}

fn recover(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    secret: &mut String,
    code: &mut String,
    password: &mut String,
    repeat: &mut String,
) -> Option<Gate> {
    let mut next = None;
    let ctx = ui.ctx().clone();
    column(
        ui,
        t,
        "Use the recovery kit",
        "Type the two codes from the kit and pick a new master password.",
        |ui| {
            parts::input_sized(
                ui,
                t,
                Id::unique("rec-secret"),
                secret,
                "Secret key A1-…",
                false,
                WIDTH,
                W::Mono,
            );
            parts::input_sized(
                ui,
                t,
                Id::unique("rec-code"),
                code,
                "Recovery code R1-…",
                false,
                WIDTH,
                W::Mono,
            );
            parts::input(
                ui,
                t,
                Id::unique("rec-pw"),
                password,
                "New master password",
                true,
                WIDTH,
            );
            parts::input(
                ui,
                t,
                Id::unique("rec-repeat"),
                repeat,
                "The same again",
                true,
                WIDTH,
            );
            let err = vault::check_password(password)
                .err()
                .or_else(|| (password != repeat).then(|| "The two do not match".into()));
            if !repeat.is_empty() {
                error_line(ui, t, &err);
            }
            ui.horizontal(|ui| {
                let ok = err.is_none() && !app.busy();
                if ui
                    .add_enabled_ui(ok, |ui| {
                        parts::button(ui, t, "Set new password", Btn::Primary, None)
                    })
                    .inner
                    .clicked()
                    && ok
                {
                    let (store, s, c, p) = (
                        app.store.clone(),
                        secret.clone(),
                        code.clone(),
                        password.clone(),
                    );
                    app.spawn(&ctx, move || match Session::recover(store, &s, &c, &p) {
                        Ok(s) => Done::Session(s),
                        Err(e) => Done::Failed(e),
                    });
                }
                if parts::button(ui, t, "Back", Btn::Ghost, None).clicked() {
                    next = Some(Gate::Lock {
                        password: String::new(),
                        use_password: true,
                    });
                }
            });
            busy_line(ui, t, app, "Opening with the recovery code…");
        },
    );
    next
}

fn kit_screen(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    kit: &mut Option<crate::vault::NewAccount>,
    saved: &mut Option<std::path::PathBuf>,
    confirmed: &mut bool,
) -> Option<Gate> {
    let mut next = None;
    // After a restore the account has no recovery code. Make one now.
    if kit.is_none() {
        let Some(s) = app.session.as_mut() else {
            return Some(Gate::Welcome);
        };
        match s.new_recovery_code() {
            Ok(code) => {
                let secret = soroi_secrets_crypto::Code::parse(
                    soroi_secrets_crypto::CodeKind::SecretKey,
                    &s.secret_key_text(),
                );
                match secret {
                    Ok(secret_key) => {
                        *kit = Some(crate::vault::NewAccount {
                            secret_key,
                            recovery_code: code,
                        })
                    }
                    Err(e) => app.toast(false, e.to_string()),
                }
            }
            Err(e) => app.toast(false, e),
        }
    }
    let k = kit.as_ref()?;
    let (sk, rc) = (k.secret_key.text(), k.recovery_code.text());
    column(
        ui,
        t,
        "Save your recovery kit",
        "Print it or keep the PDF offline. Without it a forgotten master password locks you out for good.",
        |ui| {
            for (label, value) in [("Secret key", &sk), ("Recovery code", &rc)] {
                parts::small(ui, t, label);
                let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 44.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 8.0, t.surface);
                parts::text(
                    ui.painter(),
                    rect.left_center() + vec2(14.0, 0.0),
                    Align2::LEFT_CENTER,
                    value,
                    W::MonoMedium,
                    15.0,
                    t.text,
                );
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if parts::button(
                    ui,
                    t,
                    "Save recovery kit PDF",
                    Btn::Primary,
                    Some(Icon::File),
                )
                .clicked()
                    && let Some(s) = &app.session
                {
                    let path = kit::default_path();
                    let created =
                        format!("Made {}", chrono::Local::now().format("%-d %b %Y %H:%M"));
                    let k = kit::Kit {
                        secret_key: &sk,
                        recovery_code: &rc,
                        account_id: s.account_id(),
                        created: &created,
                    };
                    match kit::save(&k, &path) {
                        Ok(()) => {
                            open_file(&path);
                            *saved = Some(path);
                        }
                        Err(e) => app.toast(false, e),
                    }
                }
            });
            if let Some(p) = saved {
                parts::small(ui, t, &format!("Saved to {}", p.display()));
            }
            parts::switch(
                ui,
                t,
                confirmed,
                "I printed or stored the kit somewhere safe",
            );
            let ok = *confirmed;
            if ui
                .add_enabled_ui(ok, |ui| {
                    parts::button(ui, t, "Open my vault", Btn::Secondary, None)
                })
                .inner
                .clicked()
                && ok
            {
                next = Some(Gate::Lock {
                    password: String::new(),
                    use_password: false,
                });
            }
        },
    );
    next
}

pub fn open_file(path: &std::path::Path) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd)
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
