//! The right pane: one item, its editor or its history.

use eframe::egui::{self, Align2, Id, Key, Rect, Sense, Ui, vec2};

use crate::app::{App, Draft, Filter};
use crate::codes::{self, Scan};
use crate::generate::{self, Recipe};
use crate::model::{Field, ItemData, Kind};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::totp;

use super::{kind_icon, when};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.draft.is_some() {
        editor(ui, t, app);
        return;
    }
    let Some(id) = app.selected.clone() else {
        empty(ui, t, app);
        return;
    };
    let Some(e) = app.session.as_ref().and_then(|s| s.entry(&id)) else {
        app.selected = None;
        return;
    };
    let (data, row) = (e.data.clone(), e.row.clone());
    header(ui, t, &data);
    ui.add_space(10.0);
    let trashed = row.deleted_at.is_some();
    ui.horizontal(|ui| {
        if trashed {
            if parts::button(ui, t, "Restore", Btn::Secondary, Some(Icon::Undo)).clicked() {
                result(app, |s| s.set_trashed(&id, false), "Restored");
            }
            if parts::button(ui, t, "Delete forever", Btn::Danger, Some(Icon::Trash)).clicked() {
                result(app, |s| s.purge(&id), "Deleted");
                app.selected = None;
            }
        } else {
            if parts::button(ui, t, "Edit", Btn::Secondary, None).clicked() {
                app.draft = Some(Draft {
                    id: Some(id.clone()),
                    urls: data.urls.join("\n"),
                    data: data.clone(),
                    reveal: false,
                });
            }
            let label = if app.history {
                "Close history"
            } else {
                "History"
            };
            if parts::button(ui, t, label, Btn::Ghost, Some(Icon::History)).clicked() {
                app.history = !app.history;
            }
            if parts::button(ui, t, "Move to trash", Btn::Ghost, Some(Icon::Trash)).clicked() {
                result(
                    app,
                    |s| s.set_trashed(&id, true),
                    "Moved to trash. It stays there 30 days",
                );
            }
        }
    });
    ui.add_space(14.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if app.history {
                history(ui, t, app, &id);
            } else {
                fields(ui, t, app, &data);
                passkeys(ui, t, app, &id, &data, trashed);
                ui.add_space(14.0);
                let by = if row.source.starts_with("agent:") {
                    " by an agent"
                } else {
                    ""
                };
                parts::small(
                    ui,
                    t,
                    &format!(
                        "Edited {}{by} · version {} · made {}",
                        when(&row.updated_at),
                        row.version,
                        when(&row.created_at)
                    ),
                );
                if trashed {
                    parts::small(
                        ui,
                        t,
                        &format!(
                            "In trash since {}. Deleted for good after 30 days.",
                            when(row.deleted_at.as_deref().unwrap_or(""))
                        ),
                    );
                }
            }
        });
}

fn result(
    app: &mut App,
    f: impl FnOnce(&mut crate::vault::Session) -> Result<(), String>,
    ok: &str,
) {
    let Some(s) = app.session.as_mut() else {
        return;
    };
    match f(s) {
        Ok(()) => app.toast(true, ok),
        Err(e) => app.toast(false, e),
    }
}

fn empty(ui: &mut Ui, t: &Theme, app: &App) {
    ui.add_space(40.0);
    let n = app.session.as_ref().map_or(0, |s| {
        s.entries
            .iter()
            .filter(|e| e.row.deleted_at.is_none())
            .count()
    });
    parts::heading(
        ui,
        t,
        if n == 0 {
            "Your vault is empty"
        } else {
            "Pick an item"
        },
        18.0,
    );
    parts::small(
        ui,
        t,
        "Fill in the browser with the Secrets button or Ctrl+Shift+L. Other windows get the same shortcut as auto-type.",
    );
    parts::small(
        ui,
        t,
        "Use secrets in commands without pasting them: soroi-secrets run -- npm start",
    );
}

fn header(ui: &mut Ui, t: &Theme, d: &ItemData) {
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        ui.painter().rect_filled(tile, 10.0, t.overlay);
        parts::icon(
            ui.painter(),
            tile.center(),
            kind_icon(d.kind()),
            20.0,
            t.text,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            parts::heading(
                ui,
                t,
                if d.name.is_empty() {
                    "Untitled"
                } else {
                    &d.name
                },
                22.0,
            );
            let site = d.site().unwrap_or_default();
            let kind = d.kind().map_or("Item", |k| k.label());
            parts::small(
                ui,
                t,
                &if site.is_empty() {
                    kind.to_string()
                } else {
                    format!("{kind} · {site}")
                },
            );
        });
    });
}

/// One value row: label above, value, and buttons on the right.
#[allow(clippy::too_many_arguments)]
fn value_row(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    key: &str,
    label: &str,
    value: &str,
    copy: &str,
    secret: bool,
    mono: bool,
) {
    let shown = !secret || app.revealed.iter().any(|r| r == key);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 8.0, t.overlay);
    parts::text(
        &p,
        rect.left_top() + vec2(14.0, 10.0),
        Align2::LEFT_TOP,
        label,
        W::Medium,
        11.0,
        t.subtle,
    );
    let text = if shown {
        value.to_string()
    } else {
        "•".repeat(12)
    };
    let font = if mono || secret { W::Mono } else { W::Regular };
    let fitted = parts::fit(&p, &text, font, 14.0, rect.width() - 110.0);
    parts::text(
        &p,
        rect.left_bottom() + vec2(14.0, -12.0),
        Align2::LEFT_BOTTOM,
        &fitted,
        font,
        14.0,
        t.text,
    );
    let mut x = rect.max.x - 38.0;
    let btn = |ui: &mut Ui, x: f32, ic: Icon, tip: &str| {
        let r = Rect::from_center_size(egui::pos2(x + 15.0, rect.center().y), vec2(30.0, 30.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            parts::icon_button(ui, t, ic, tip)
        })
        .inner
        .clicked()
    };
    if btn(ui, x, Icon::Copy, "Copy") {
        let ctx = ui.ctx().clone();
        app.copy(&ctx, copy, label);
    }
    if secret {
        x -= 34.0;
        if btn(
            ui,
            x,
            if shown { Icon::EyeOff } else { Icon::Eye },
            if shown { "Hide" } else { "Show" },
        ) {
            if shown {
                app.revealed.retain(|r| r != key);
            } else {
                app.revealed.push(key.to_string());
            }
        }
    }
    ui.add_space(4.0);
}

fn fields(ui: &mut Ui, t: &Theme, app: &mut App, d: &ItemData) {
    ui.spacing_mut().item_spacing.y = 6.0;
    if !d.username.is_empty() {
        value_row(
            ui,
            t,
            app,
            "username",
            "Username",
            &d.username,
            &d.username,
            false,
            false,
        );
    }
    for f in &d.fields {
        let label = if f.label.is_empty() { &f.id } else { &f.label };
        if f.kind == "totp" {
            match totp::current(&f.value) {
                Some((code, left)) => {
                    let shown = format!(
                        "{} {}   {left} s",
                        &code[..code.len() / 2],
                        &code[code.len() / 2..]
                    );
                    value_row(ui, t, app, &f.id, label, &shown, &code, false, true);
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(1));
                }
                None => value_row(
                    ui,
                    t,
                    app,
                    &f.id,
                    label,
                    "Not a valid one-time code secret",
                    "",
                    false,
                    false,
                ),
            }
        } else if f.kind == "secret"
            && ((d.kind() == Some(Kind::Env) && f.id == "env")
                || (d.kind() == Some(Kind::Note) && f.id == "text"))
        {
            env_block(ui, t, app, f);
        } else {
            value_row(
                ui,
                t,
                app,
                &f.id,
                label,
                &f.value,
                &f.value,
                f.is_secret(),
                f.kind != "text",
            );
        }
    }
    for (i, u) in d.urls.iter().enumerate() {
        value_row(
            ui,
            t,
            app,
            &format!("url{i}"),
            "Website",
            u,
            u,
            false,
            false,
        );
    }
    if !d.notes.is_empty() {
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(t.overlay)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                parts::small(ui, t, "Notes");
                ui.label(
                    egui::RichText::new(&d.notes)
                        .color(t.text)
                        .font(crate::theme::font(W::Regular, 13.0)),
                );
            });
    }
}

/// Each passkey with its site and account. Delete writes a new version without it; history
/// keeps the old one.
fn passkeys(ui: &mut Ui, t: &Theme, app: &mut App, id: &str, d: &ItemData, trashed: bool) {
    let can_edit = app
        .session
        .as_ref()
        .and_then(|s| s.entry(id).map(|e| s.can_edit(&e.row.vault_id)))
        .unwrap_or(false);
    for pk in &d.passkeys {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(rect, 8.0, t.overlay);
        parts::text(
            &p,
            rect.left_top() + vec2(14.0, 10.0),
            Align2::LEFT_TOP,
            &format!("Passkey · {}", pk.rp_id),
            W::Medium,
            11.0,
            t.subtle,
        );
        let made = when(&pk.created_at);
        let text = if made.is_empty() {
            pk.label().to_string()
        } else {
            format!("{} · made {made}", pk.label())
        };
        parts::text(
            &p,
            rect.left_bottom() + vec2(14.0, -12.0),
            Align2::LEFT_BOTTOM,
            &parts::fit(&p, &text, W::Regular, 14.0, rect.width() - 70.0),
            W::Regular,
            14.0,
            t.text,
        );
        if !can_edit || trashed {
            ui.add_space(4.0);
            continue;
        }
        let r = Rect::from_center_size(
            egui::pos2(rect.max.x - 23.0, rect.center().y),
            vec2(30.0, 30.0),
        );
        let delete = ui
            .scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                parts::icon_button(ui, t, Icon::Trash, "Delete passkey")
            })
            .inner
            .clicked();
        if delete {
            let mut next = d.clone();
            next.passkeys
                .retain(|k| k.credential_id != pk.credential_id);
            result(
                app,
                |s| s.update(id, next),
                "Passkey deleted. History keeps the old version",
            );
        }
        ui.add_space(4.0);
    }
}

/// A multi-line secret: an env file (values hidden per line) or a note's text.
fn env_block(ui: &mut Ui, t: &Theme, app: &mut App, f: &Field) {
    let shown = app.revealed.iter().any(|r| r == &f.id);
    let env = f.id == "env";
    let lines: Vec<(String, zeroize::Zeroizing<String>)> = if env {
        crate::refs::parse_dotenv(&f.value)
    } else {
        f.value
            .lines()
            .map(|l| (String::new(), zeroize::Zeroizing::new(l.to_string())))
            .collect()
    };
    egui::Frame::NONE
        .fill(t.overlay)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let title = if env {
                    format!("Env file · {} variables", lines.len())
                } else {
                    f.label.clone()
                };
                parts::small(ui, t, &title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::icon_button(ui, t, Icon::Copy, "Copy").clicked() {
                        let ctx = ui.ctx().clone();
                        app.copy(&ctx, &f.value, if env { "Env file" } else { "Text" });
                    }
                    if parts::icon_button(
                        ui,
                        t,
                        if shown { Icon::EyeOff } else { Icon::Eye },
                        "Show values",
                    )
                    .clicked()
                    {
                        if shown {
                            app.revealed.retain(|r| r != &f.id);
                        } else {
                            app.revealed.push(f.id.clone());
                        }
                    }
                });
            });
            if !env && !shown {
                ui.label(
                    egui::RichText::new("•".repeat(10))
                        .font(crate::theme::font(W::Mono, 13.0))
                        .color(t.text),
                );
                return;
            }
            for (k, v) in &lines {
                let value = if shown {
                    v.to_string()
                } else {
                    "•".repeat(10)
                };
                let line = if env { format!("{k}={value}") } else { value };
                ui.label(
                    egui::RichText::new(line)
                        .font(crate::theme::font(
                            if env { W::Mono } else { W::Regular },
                            13.0,
                        ))
                        .color(t.text),
                );
            }
        });
}

fn history(ui: &mut Ui, t: &Theme, app: &mut App, id: &str) {
    let Some(s) = &app.session else { return };
    let versions = s.history(id);
    let current = s.entry(id).map(|e| e.row.version).unwrap_or(0);
    parts::small(
        ui,
        t,
        "Every save is a version. Restoring writes an old version again as the newest.",
    );
    ui.add_space(6.0);
    let mut restore = None;
    for (i, (v, data)) in versions.iter().enumerate() {
        let older = versions.get(i + 1).and_then(|(_, d)| d.as_ref().ok());
        let summary = match data {
            Ok(d) => changes(d, older),
            Err(e) => format!("Does not open: {e}"),
        };
        let who = if v.source.starts_with("agent:") {
            "an agent"
        } else {
            "you"
        };
        egui::Frame::NONE
            .fill(t.overlay)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let now = if v.version == current {
                            " · current"
                        } else {
                            ""
                        };
                        ui.label(
                            egui::RichText::new(format!("Version {}{now}", v.version))
                                .font(crate::theme::font(W::SemiBold, 13.0))
                                .color(t.text),
                        );
                        parts::small(
                            ui,
                            t,
                            &format!("{} by {who} · {summary}", when(&v.updated_at)),
                        );
                    });
                    if v.version != current && data.is_ok() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if parts::button(ui, t, "Restore", Btn::Secondary, Some(Icon::Undo))
                                .clicked()
                            {
                                restore = Some(v.version);
                            }
                        });
                    }
                });
            });
    }
    if let Some(v) = restore {
        let id = id.to_string();
        result(
            app,
            |s| s.restore_version(&id, v),
            &format!("Version {v} restored"),
        );
    }
}

/// What a version changed, in words. Values are never shown here.
fn changes(d: &ItemData, older: Option<&ItemData>) -> String {
    let Some(o) = older else { return "made".into() };
    let mut out = vec![];
    if d.name != o.name {
        out.push("name".to_string());
    }
    if d.username != o.username {
        out.push("username".into());
    }
    if d.urls != o.urls {
        out.push("websites".into());
    }
    if d.notes != o.notes {
        out.push("notes".into());
    }
    if d.passkeys.len() > o.passkeys.len() {
        out.push("passkey added".into());
    } else if d.passkeys != o.passkeys {
        out.push("passkeys".into());
    }
    for f in &d.fields {
        match o.field(&f.id) {
            Some(of) if of.value == f.value && of.label == f.label => {}
            _ => out.push(if f.label.is_empty() {
                f.id.to_lowercase()
            } else {
                f.label.to_lowercase()
            }),
        }
    }
    for f in &o.fields {
        if d.field(&f.id).is_none() {
            out.push(format!("{} removed", f.label.to_lowercase()));
        }
    }
    if out.is_empty() {
        "no visible change".into()
    } else {
        format!("changed {}", out.join(", "))
    }
}

fn editor(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(mut draft) = app.draft.take() else {
        return;
    };
    let mut close = false;
    let mut save = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    parts::heading(
        ui,
        t,
        if draft.id.is_some() {
            "Edit item"
        } else {
            "New item"
        },
        20.0,
    );
    ui.add_space(8.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 50.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let w = ui.available_width().min(620.0);
        if draft.id.is_none() {
            ui.horizontal(|ui| {
                for k in Kind::ALL {
                    let kind = if draft.data.kind() == Some(k) { Btn::Primary } else { Btn::Secondary };
                    if parts::button(ui, t, k.label(), kind, Some(kind_icon(Some(k)))).clicked() && draft.data.kind() != Some(k) {
                        let name = std::mem::take(&mut draft.data.name);
                        draft.data = ItemData::new(k);
                        draft.data.name = name;
                    }
                }
            });
        }
        let kind = draft.data.kind();
        let name = parts::input_sized(ui, t, Id::unique("ed-name"), &mut draft.data.name, "Name", false, w, W::SemiBold);
        if draft.id.is_none() && ui.memory(|m| m.focused().is_none()) {
            name.request_focus();
        }
        if matches!(kind, Some(Kind::Login | Kind::ApiKey)) {
            parts::small(ui, t, "Websites, one per line. Fill offers this item only on exactly these sites.");
            parts::area(ui, t, Id::unique("ed-urls"), &mut draft.urls, "https://example.com", 1, false);
        }
        if kind == Some(Kind::Login) {
            parts::input(ui, t, Id::unique("ed-user"), &mut draft.data.username, "Username or email", false, w);
        }
        let mut remove = None;
        let mut scan = None;
        let n = draft.data.fields.len();
        for i in 0..n {
            let f = &mut draft.data.fields[i];
            if kind == Some(Kind::Env) && f.id == "env" {
                parts::small(ui, t, "Env file. soroi-secrets run fills every variable when a .env line points here.");
                parts::area(ui, t, Id::unique(("ed-env", i)), &mut f.value, "KEY=value", 8, true);
                continue;
            }
            if kind == Some(Kind::Note) && f.id == "text" {
                parts::small(ui, t, "Text. Kept hidden until you show it.");
                parts::area(ui, t, Id::unique(("ed-text", i)), &mut f.value, "Text", 6, false);
                continue;
            }
            ui.horizontal(|ui| {
                parts::input(ui, t, Id::unique(("ed-label", i)), &mut f.label, "Label", false, 150.0);
                let vw = (w - 150.0 - 8.0 - 3.0 * 38.0).max(120.0);
                let vw = if f.kind == "totp" { vw + 38.0 } else { vw };
                let hint = if f.kind == "totp" { "otpauth://… or the base32 secret" } else { "Value" };
                parts::input_sized(ui, t, Id::unique(("ed-value", i)), &mut f.value, hint, f.kind == "secret" && !draft.reveal, vw, W::Mono);
                if f.kind == "totp" && parts::icon_button(ui, t, Icon::Scan, "Scan the QR code on screen").clicked() {
                    scan = Some(i);
                }
                if f.kind == "secret" {
                    if parts::icon_button(ui, t, Icon::Dice, "Generate").clicked() {
                        f.value = generate::password(Recipe::default()).to_string();
                        draft.reveal = true;
                    }
                    if parts::icon_button(ui, t, if draft.reveal { Icon::EyeOff } else { Icon::Eye }, "Show").clicked() {
                        draft.reveal = !draft.reveal;
                    }
                }
                if parts::icon_button(ui, t, Icon::X, "Remove field").clicked() {
                    remove = Some(i);
                }
            });
            if f.kind == "totp" && !f.value.is_empty() && !totp::valid(&f.value) {
                parts::small(ui, t, "This is not a one-time code secret yet.");
            }
        }
        if let Some(i) = remove {
            draft.data.fields.remove(i);
        }
        if let Some(i) = scan {
            match crate::qr::scan_screen().map(|texts| codes::one_code(&texts)) {
                Ok(Scan::Code(link)) => {
                    draft.data.fields[i].value = link;
                    app.toast(true, "2FA code added from the screen");
                }
                Ok(Scan::Many(n)) => app.toast(false, format!("This QR code holds {n} codes. Use Import 2FA codes in the sidebar")),
                Ok(Scan::Nothing) => app.toast(false, "No 2FA QR code on screen. Show it next to this window and scan again"),
                Err(e) => app.toast(false, e),
            }
        }
        ui.horizontal(|ui| {
            let next = draft.data.fields.len() + 1;
            if parts::button(ui, t, "Add secret field", Btn::Ghost, Some(Icon::Plus)).clicked() {
                let id = if draft.data.field("password").is_none() { "password".to_string() } else { format!("field{next}") };
                let label = if id == "password" { "Password" } else { "" };
                draft.data.fields.push(Field::new(&id, label, "secret", ""));
            }
            if parts::button(ui, t, "Add text field", Btn::Ghost, Some(Icon::Plus)).clicked() {
                draft.data.fields.push(Field::new(&format!("field{next}"), "", "text", ""));
            }
            if draft.data.totp().is_none()
                && !draft.data.fields.iter().any(|f| f.kind == "totp")
                && parts::button(ui, t, "Add one-time code", Btn::Ghost, Some(Icon::Clock)).clicked()
            {
                draft.data.fields.push(Field::new("totp", "One-time code", "totp", ""));
            }
        });
        parts::small(ui, t, "Notes");
        parts::area(ui, t, Id::unique("ed-notes"), &mut draft.data.notes, "Anything else", 3, false);
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if parts::button(ui, t, "Save", Btn::Primary, Some(Icon::Check)).clicked() {
            save = true;
        }
        if parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked() {
            close = true;
        }
        parts::small(ui, t, &super::key_hint("Ctrl+S saves, Esc cancels"));
    });
    if save {
        draft.data.urls = draft
            .urls
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        if draft.data.name.trim().is_empty() {
            draft.data.name = draft.data.site().unwrap_or_else(|| "Untitled".into());
        }
        draft
            .data
            .fields
            .retain(|f| !(f.kind == "text" && f.label.is_empty() && f.value.is_empty()));
        let Some(s) = app.session.as_mut() else {
            return;
        };
        let res = match &draft.id {
            Some(id) => s.update(id, draft.data.clone()).map(|_| id.clone()),
            None => s.add(None, draft.data.clone()),
        };
        match res {
            Ok(id) => {
                app.selected = Some(id);
                if app.filter == Filter::Trash {
                    app.filter = Filter::All;
                }
                app.toast(true, "Saved");
                return;
            }
            Err(e) => app.toast(false, e),
        }
    }
    if !close {
        app.draft = Some(draft);
    }
}
