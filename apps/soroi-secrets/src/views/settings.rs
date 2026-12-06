//! Settings: look, locking, master password and recovery kit, backups, browsers, shortcut and
//! the commands `run` may use without asking.

use std::path::PathBuf;

use eframe::egui::{self, Id, Ui, vec2};

use crate::app::{App, Gate};
use crate::backup;
use crate::nativehost;
use crate::settings;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W};

pub const SHORTCUT: &str = "CTRL + SHIFT + L";

pub fn hyprland_line() -> String {
    format!(
        "hl.bind(\"{SHORTCUT}\", hl.dsp.exec_cmd(\"soroi-secrets fill\"), {{ non_consuming = true }})"
    )
}

fn hyprland_config() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("hypr").join("hyprland.lua")).filter(|p| p.exists())
}

fn shortcut_bound() -> bool {
    hyprland_config()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|lua| {
            soroi_desktop_keys::lua_binds(&lua).iter().any(|b| {
                b.command
                    .as_deref()
                    .is_some_and(|c| c.contains("soroi-secrets fill"))
            })
        })
}

/// The unpacked extension: next to the installed binary, else this source tree.
pub fn extension_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SOROI_SECRETS_EXTENSION") {
        return PathBuf::from(d);
    }
    let installed = std::env::current_exe().ok().and_then(|e| {
        Some(
            e.parent()?
                .parent()?
                .join("share")
                .join("soroi-secrets")
                .join("extension"),
        )
    });
    match installed {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/extension/dist")),
    }
}

fn section(ui: &mut Ui, t: &Theme, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(t.surface)
        .corner_radius(10)
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            parts::heading(ui, t, title, 15.0);
            body(ui);
        });
}

fn choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    t: &Theme,
    _id: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (v, label) in options {
            let kind = if *value == *v {
                Btn::Primary
            } else {
                Btn::Secondary
            };
            if parts::button(ui, t, label, kind, None).clicked() && *value != *v {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(720.0);
            parts::heading(ui, t, "Settings", 22.0);
            parts::small(
                ui,
                t,
                &format!("Saved in {}", crate::app::settings_path().display()),
            );
            look(ui, t, app);
            security(ui, t, app);
            backups(ui, t, app);
            browsers(ui, t, app);
            shortcut(ui, t, app);
            commands(ui, t, app);
            account(ui, t, app);
            ui.add_space(20.0);
        });
}

fn look(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Look", |ui| {
        let mut options: Vec<(Choice, &str)> = vec![(Choice::System, "System")];
        options.extend(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())));
        if choice(ui, t, "theme", &mut app.settings.theme, &options) {
            app.settings.save();
        }
    });
}

fn security(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Locking", |ui| {
        parts::small(
            ui,
            t,
            "Lock after this long without use. Unlocking again takes one click until the next restart, or 14 days.",
        );
        if choice(
            ui,
            t,
            "lock",
            &mut app.settings.lock_minutes,
            &[
                (1, "1 min"),
                (5, "5 min"),
                (10, "10 min"),
                (30, "30 min"),
                (60, "1 hour"),
                (0, "Never"),
            ],
        ) {
            app.settings.save();
        }
        parts::small(ui, t, "Clear a copied value from the clipboard after:");
        if choice(
            ui,
            t,
            "clip",
            &mut app.settings.clear_clipboard_secs,
            &[(15, "15 s"), (30, "30 s"), (60, "1 min"), (0, "Never")],
        ) {
            app.settings.save();
        }
        if parts::button(
            ui,
            t,
            "Lock now and ask for the master password",
            Btn::Secondary,
            Some(Icon::Lock),
        )
        .clicked()
        {
            if let Some(s) = &app.session {
                s.forget_quick();
            }
            app.lock();
            app.gate = Gate::Lock {
                password: String::new(),
                use_password: true,
            };
        }
    });
    section(ui, t, "Master password and recovery kit", |ui| {
        let (cur, new, rep) = &mut app.change_pw;
        let w = 300.0;
        parts::input(
            ui,
            t,
            Id::unique("pw-cur"),
            cur,
            "Current master password",
            true,
            w,
        );
        parts::input(
            ui,
            t,
            Id::unique("pw-new"),
            new,
            "New master password",
            true,
            w,
        );
        parts::input(ui, t, Id::unique("pw-rep"), rep, "The same again", true, w);
        let mut msg = None;
        if parts::button(ui, t, "Change master password", Btn::Secondary, None).clicked() {
            msg = Some(if new != rep {
                Err("The two do not match".to_string())
            } else if let Some(s) = app.session.as_mut() {
                s.change_password(cur, new)
                    .map(|_| "Master password changed".to_string())
            } else {
                Err("Locked".into())
            });
        }
        match msg {
            Some(Ok(m)) => {
                app.change_pw = Default::default();
                app.toast(true, m);
            }
            Some(Err(e)) => app.toast(false, e),
            None => {}
        }
        ui.add_space(6.0);
        parts::small(
            ui,
            t,
            "A new recovery kit makes a new recovery code. The old code stops working. Your secret key stays.",
        );
        if parts::button(
            ui,
            t,
            "Make a new recovery kit",
            Btn::Secondary,
            Some(Icon::File),
        )
        .clicked()
        {
            app.gate = Gate::Kit {
                kit: None,
                saved: None,
                confirmed: false,
            };
            app.show_settings = false;
        }
        if let Some(s) = &app.session {
            parts::small(
                ui,
                t,
                &format!(
                    "Key fingerprint {}. Teammates can compare it with the one on your Soroi person page.",
                    s.fingerprint()
                ),
            );
        }
    });
}

fn backups(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Backups", |ui| {
        parts::small(
            ui,
            t,
            "One encrypted file a day, the newest 30 kept. Your master password and secret key open it without any server: soroi-secrets backup open <file>.",
        );
        if parts::switch(ui, t, &mut app.settings.backups, "Daily backups").changed() {
            app.settings.save();
        }
        let mut dir = app.settings.backup_dir.display().to_string();
        if parts::input(
            ui,
            t,
            Id::unique("backup-dir"),
            &mut dir,
            "Folder",
            false,
            460.0,
        )
        .changed()
        {
            app.settings.backup_dir = PathBuf::from(dir.trim());
            app.settings.save();
        }
        match backup::newest(&app.settings.backup_dir) {
            Some(p) => parts::small(
                ui,
                t,
                &format!(
                    "Newest: {}",
                    p.file_name().and_then(|n| n.to_str()).unwrap_or("")
                ),
            ),
            None => parts::small(ui, t, "No backup in this folder yet."),
        }
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Back up now", Btn::Secondary, None).clicked()
                && let Some(s) = &app.session
            {
                let name = format!(
                    "secrets-backup-{}.json",
                    chrono::Local::now().format("%Y-%m-%d")
                );
                let path = app.settings.backup_dir.join(name);
                match backup::write(s, &path) {
                    Ok(()) => app.toast(true, format!("Saved {}", path.display())),
                    Err(e) => app.toast(false, e),
                }
            }
            if parts::button(ui, t, "Open folder", Btn::Ghost, None).clicked() {
                let _ = std::fs::create_dir_all(&app.settings.backup_dir);
                super::gate::open_file(&app.settings.backup_dir);
            }
        });
    });
}

fn browsers(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Browsers", |ui| {
        parts::small(
            ui,
            t,
            "The extension fills only when you click its button, press Ctrl+Shift+L or pick it from the menu. It cannot read pages on its own. You pick the login here, in a Secrets window that shows the site.",
        );
        let installed = nativehost::installed();
        if installed.is_empty() {
            parts::small(ui, t, "Not set up yet.");
        } else {
            for p in &installed {
                parts::small(ui, t, &format!("Connected: {}", p.display()));
            }
        }
        if parts::button(ui, t, "Connect browsers", Btn::Secondary, Some(Icon::Globe)).clicked() {
            match nativehost::install() {
                Ok(v) if v.is_empty() => app.toast(
                    false,
                    "No Chrome, Chromium, Brave, Edge, Vivaldi or Firefox profile found",
                ),
                Ok(v) => app.toast(true, format!("Connected {} browser folder(s)", v.len())),
                Err(e) => app.toast(false, e),
            }
        }
        let dir = extension_dir();
        parts::small(
            ui,
            t,
            &format!(
                "Then load the extension: Chrome, Brave or Edge from {}/chrome (Extensions, Developer mode, Load unpacked). Firefox from {}/firefox (about:debugging, Load temporary add-on).",
                dir.display(),
                dir.display()
            ),
        );
        if parts::button(ui, t, "Copy extension folder", Btn::Ghost, Some(Icon::Copy)).clicked() {
            let ctx = ui.ctx().clone();
            ctx.copy_text(dir.display().to_string());
            app.toast(true, "Folder copied");
        }
    });
}

fn shortcut(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Fill shortcut in other windows", |ui| {
        parts::small(
            ui,
            t,
            "Ctrl+Shift+L types the next step (username, password, code) into a window that is not a browser. Each press types one step. It never presses Enter.",
        );
        let line = hyprland_line();
        ui.label(
            egui::RichText::new(&line)
                .font(crate::theme::font(W::Mono, 12.0))
                .color(t.text),
        );
        ui.horizontal(|ui| {
            if shortcut_bound() {
                parts::small(ui, t, "Bound in hyprland.lua.");
            } else if let Some(cfg) = hyprland_config()
                && parts::button(ui, t, "Add to hyprland.lua", Btn::Secondary, Some(Icon::Plus)).clicked()
            {
                let add = format!("\n-- Secrets: fill or auto-type. Non-consuming, so browsers get the key too.\n{line}\n");
                let res = std::fs::OpenOptions::new().append(true).open(&cfg).and_then(|mut f| std::io::Write::write_all(&mut f, add.as_bytes()));
                match res {
                    Ok(()) => app.toast(true, "Added. Hyprland reloads it on save"),
                    Err(e) => app.toast(false, e.to_string()),
                }
            }
            if parts::button(ui, t, "Copy line", Btn::Ghost, Some(Icon::Copy)).clicked() {
                ui.ctx().copy_text(line.clone());
            }
        });
        parts::small(
            ui,
            t,
            "Other desktops: bind the same keys to `soroi-secrets fill`.",
        );
    });
}

fn commands(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Commands allowed without asking", |ui| {
        parts::small(
            ui,
            t,
            "soroi-secrets run asks here the first time a command in a folder wants secrets. These ran with \"Always allow\".",
        );
        let mut rules = settings::run_rules();
        if rules.is_empty() {
            parts::small(ui, t, "None yet.");
        }
        let mut remove = None;
        for (i, r) in rules.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(r.command.join(" "))
                            .font(crate::theme::font(W::Mono, 12.0))
                            .color(t.text),
                    );
                    parts::small(ui, t, &format!("in {} · {} secret(s)", r.cwd, r.refs.len()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::icon_button(ui, t, Icon::X, "Ask again next time").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            rules.remove(i);
            if let Err(e) = settings::save_run_rules(&rules) {
                app.toast(false, e);
            }
        }
    });
}

fn account(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Soroi", |ui| {
        let local = app.session.as_ref().is_none_or(|s| s.account.local);
        if local {
            parts::small(
                ui,
                t,
                "Saved on this computer only. Sync with your phone and the web app comes with Soroi Secrets end-to-end encryption; the server will only ever see encrypted data.",
            );
        } else {
            parts::small(ui, t, "Connected to Soroi.");
        }
    });
}
