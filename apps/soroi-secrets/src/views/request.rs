//! Request windows: the fill picker with the page origin, save a login, generate a password,
//! approve a `run` command, and pick what to auto-type. In serve mode the request is the whole
//! window; with the main window open it gets a window of its own.

use eframe::egui::{self, Align2, Id, Key, Sense, Ui, ViewportBuilder, ViewportId, vec2};
use serde_json::json;
use zeroize::Zeroizing;

use crate::app::{App, Done, Req, host, type_now};
use crate::generate;
use crate::ipc::{self, Ask, PageFields};
use crate::model::{Field, ItemData, Kind};
use crate::passkeys;
use crate::requests::{self, NOTHING_LEFT};
use crate::settings::{self, RunRule};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::vault::Session;

pub const SIZE: [f32; 2] = [480.0, 600.0];

pub fn title(ask: &Ask) -> &'static str {
    match ask {
        Ask::Fill { .. } => "Fill with Secrets",
        Ask::Save { .. } => "Save login",
        Ask::Generate { .. } => "New password",
        Ask::Run { .. } => "Allow command",
        Ask::AutoType { .. } => "Type with Secrets",
        Ask::PasskeyCreate { .. } => "Save passkey",
        Ask::PasskeyGet { .. } => "Sign in with a passkey",
        _ => "Secrets",
    }
}

/// Serve mode: the request fills the root window.
pub fn root(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    if let Some(r) = app.queue.front() {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Title(title(&r.ask).into()));
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(full.shrink(22.0)), |ui| {
        body(ui, t, app)
    });
    super::toast(ui, t, app);
}

/// Main window open: the request gets its own small window.
pub fn window(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(r) = app.queue.front() else { return };
    let builder = ViewportBuilder::default()
        .with_title(title(&r.ask))
        .with_app_id("soroi-secrets")
        .with_inner_size(SIZE)
        .with_min_inner_size([400.0, 420.0]);
    ctx.show_viewport_immediate(
        ViewportId::from_hash_of("secrets-request"),
        builder,
        |ui, _| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                app.queue.pop_front();
                return;
            }
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, t.base);
            ui.scope_builder(egui::UiBuilder::new().max_rect(full.shrink(22.0)), |ui| {
                body(ui, t, app)
            });
        },
    );
}

fn origin_header(ui: &mut Ui, t: &Theme, lead: &str, ic: Icon, origin: &str, sub: &str) {
    parts::small(ui, t, lead);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, t.surface);
    parts::icon(
        ui.painter(),
        rect.left_center() + vec2(20.0, 0.0),
        ic,
        16.0,
        t.subtle,
    );
    let s = parts::fit(
        ui.painter(),
        origin,
        W::MonoMedium,
        15.0,
        rect.width() - 54.0,
    );
    parts::text(
        ui.painter(),
        rect.left_center() + vec2(38.0, 0.0),
        Align2::LEFT_CENTER,
        &s,
        W::MonoMedium,
        15.0,
        t.text,
    );
    if !sub.is_empty() {
        parts::small(ui, t, sub);
    }
    ui.add_space(6.0);
}

fn body(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(mut req) = app.queue.pop_front() else {
        return;
    };
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    let mut done = false;
    if app.session.is_none() {
        unlock(ui, t, app, &mut req);
    } else {
        done = match &req.ask {
            Ask::Fill { .. } => fill(ui, t, app, &mut req),
            Ask::Save { .. } | Ask::Generate { .. } => save(ui, t, app, &mut req),
            Ask::Run { .. } => run(ui, t, app, &mut req),
            Ask::AutoType { .. } => autotype(ui, t, app, &mut req),
            Ask::PasskeyCreate { .. } => passkey_create(ui, t, app, &mut req),
            Ask::PasskeyGet { .. } => passkey_get(ui, t, app, &mut req),
            _ => {
                req.answer(ipc::error("Unknown request"));
                true
            }
        };
    }
    if !done {
        app.queue.push_front(req);
    }
}

fn context_line(ask: &Ask) -> (String, String) {
    match ask {
        Ask::Fill { origin, title, .. } => (origin.clone(), title.clone()),
        Ask::Save { origin, title, .. } | Ask::Generate { origin, title, .. } => {
            (origin.clone(), title.clone())
        }
        Ask::Run { command, cwd, .. } => (command.join(" "), cwd.clone()),
        Ask::AutoType { window } => (window.title.clone(), window.class.clone()),
        Ask::PasskeyCreate { origin, user, .. } => {
            (origin.clone(), format!("New passkey for {}", user.name))
        }
        Ask::PasskeyGet { origin, .. } => (origin.clone(), "Sign in with a passkey".into()),
        _ => (String::new(), String::new()),
    }
}

fn unlock(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) {
    let (main, sub) = context_line(&req.ask);
    let ic = if matches!(req.ask, Ask::Run { .. } | Ask::AutoType { .. }) {
        Icon::Terminal
    } else {
        Icon::Globe
    };
    origin_header(
        ui,
        t,
        "Secrets is locked. A request is waiting:",
        ic,
        &main,
        &sub,
    );
    if Session::has_quick(&app.store) {
        let go = parts::button(ui, t, "Unlock", Btn::Primary, Some(Icon::Lock));
        if go.clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
            match Session::unlock_quick(app.store.clone()) {
                Some(Ok(s)) => app.session = Some(s),
                Some(Err(e)) => req.error = Some(e),
                None => req.error = Some("Type your master password".into()),
            }
        }
    } else if !app.store.has_account() {
        parts::small(
            ui,
            t,
            "There is no vault on this computer yet. Open Secrets to make one.",
        );
    } else {
        let pw = parts::input(
            ui,
            t,
            Id::unique("req-unlock"),
            &mut req.unlock,
            "Master password",
            true,
            ui.available_width(),
        );
        if ui.memory(|m| m.focused().is_none()) {
            pw.request_focus();
        }
        let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (parts::button(ui, t, "Unlock", Btn::Primary, Some(Icon::Lock)).clicked() || enter)
            && !app.busy()
            && !req.unlock.is_empty()
        {
            let (store, pw) = (app.store.clone(), std::mem::take(&mut req.unlock));
            let ctx = ui.ctx().clone();
            app.spawn(&ctx, move || match Session::unlock_password(store, &pw) {
                Ok(s) => Done::Session(s),
                Err(e) => Done::Failed(e),
            });
        }
        if app.busy() {
            ui.spinner();
        }
    }
    error(ui, t, &req.error);
    if req.ask.passkey_request().is_some() {
        other_app_button(ui, t, req);
    }
    cancel_row(ui, t, req);
}

/// Hands a passkey request back to the browser: its own passkeys, a phone or a security key.
fn other_app_button(ui: &mut Ui, t: &Theme, req: &mut Req) -> bool {
    if parts::button(ui, t, "Use another passkey app", Btn::Secondary, None).clicked() {
        req.answer(ipc::fallback());
        return true;
    }
    false
}

/// The RP id under the origin, when the site uses a parent domain.
fn rp_line(origin: &str, rp_id: &str) -> String {
    let site = host(origin);
    if site.split(':').next() == Some(rp_id) {
        String::new()
    } else {
        format!("Passkey domain: {rp_id}")
    }
}

fn passkey_get(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let Ask::PasskeyGet {
        origin,
        rp_id,
        allow,
        client_data_hash,
        ..
    } = &req.ask
    else {
        return true;
    };
    let (origin, rp_id, allow, hash) = (
        origin.clone(),
        rp_id.clone(),
        allow.clone(),
        client_data_hash.clone(),
    );
    origin_header(
        ui,
        t,
        "Sign in on",
        Icon::Globe,
        &origin,
        &rp_line(&origin, &rp_id),
    );
    let Some(s) = app.session.as_ref() else {
        return false;
    };
    let rows: Vec<(String, String, String)> = passkeys::for_site(s, &rp_id, &allow)
        .iter()
        .map(|(e, p)| {
            (
                format!("{}\n{}", e.row.id, p.credential_id),
                p.label().to_string(),
                format!("Passkey in {}", e.data.name),
            )
        })
        .collect();
    if rows.is_empty() {
        parts::small(ui, t, "No passkey for this site in Secrets.");
    } else {
        parts::small(
            ui,
            t,
            "Pick the account. Secrets signs in for you; nothing else leaves the app.",
        );
    }
    if let Some(picked) = pick_list(ui, t, req, &rows, ui.available_height() - 110.0) {
        let (item, cred) = picked.split_once('\n').unwrap_or_default();
        match passkeys::sign(s, item, cred, &rp_id, &hash) {
            Ok(answer) => {
                req.answer(answer);
                return true;
            }
            Err(e) => req.error = Some(e),
        }
    }
    error(ui, t, &req.error);
    let mut finished = false;
    ui.horizontal(|ui| {
        finished = other_app_button(ui, t, req) || cancel_row(ui, t, req);
    });
    finished
}

fn passkey_create(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let Ask::PasskeyCreate {
        origin,
        rp_id,
        rp_name,
        user,
        client_data_hash,
        ..
    } = &req.ask
    else {
        return true;
    };
    let (origin, rp_id, rp_name, user, hash) = (
        origin.clone(),
        rp_id.clone(),
        rp_name.clone(),
        user.clone(),
        client_data_hash.clone(),
    );
    let account = if user.display_name.is_empty() || user.display_name == user.name {
        user.name.clone()
    } else {
        format!("{} ({})", user.display_name, user.name)
    };
    origin_header(
        ui,
        t,
        "Save a passkey for",
        Icon::Globe,
        &origin,
        &rp_line(&origin, &rp_id),
    );
    parts::small(ui, t, &format!("Account: {account}"));
    let Some(s) = app.session.as_mut() else {
        return false;
    };
    let existing: Vec<(String, String, String)> = passkeys::items_for_site(s, &rp_id)
        .iter()
        .map(|e| {
            (
                e.row.id.clone(),
                e.data.name.clone(),
                e.data.username.clone(),
            )
        })
        .collect();
    if !req.prepared {
        req.prepared = true;
        req.target = existing
            .iter()
            .find(|(_, _, u)| !u.is_empty() && *u == user.name)
            .map(|(id, _, _)| id.clone());
    }
    if !existing.is_empty() {
        parts::small(ui, t, "Save in");
        ui.horizontal_wrapped(|ui| {
            let kind = |on| if on { Btn::Primary } else { Btn::Secondary };
            if parts::button(ui, t, "New item", kind(req.target.is_none()), None).clicked() {
                req.target = None;
            }
            for (id, name, username) in &existing {
                let label = if username.is_empty() {
                    format!("Add to {name}")
                } else {
                    format!("Add to {name} ({username})")
                };
                if parts::button(ui, t, &label, kind(req.target.as_deref() == Some(id)), None)
                    .clicked()
                {
                    req.target = Some(id.clone());
                }
            }
        });
    }
    if req.target.is_none() {
        parts::input_sized(
            ui,
            t,
            Id::unique("passkey-name"),
            &mut req.name,
            "Name",
            false,
            ui.available_width(),
            W::SemiBold,
        );
    }
    parts::small(
        ui,
        t,
        "The passkey syncs to your other devices, end-to-end encrypted. Deleting the item deletes it everywhere.",
    );
    error(ui, t, &req.error);
    let mut finished = false;
    ui.horizontal(|ui| {
        let save = parts::button(ui, t, "Save passkey", Btn::Primary, Some(Icon::Key)).clicked()
            || ui.input(|i| i.key_pressed(Key::Enter));
        if save {
            let target = match &req.target {
                Some(id) => passkeys::Target::Item(id.clone()),
                None if req.name.trim().is_empty() => passkeys::Target::New(host(&origin)),
                None => passkeys::Target::New(req.name.trim().to_string()),
            };
            match passkeys::create(s, &origin, &rp_id, &rp_name, &user, &hash, target) {
                Ok(answer) => {
                    req.answer(answer);
                    finished = true;
                }
                Err(e) => req.error = Some(e),
            }
        }
        if !finished {
            finished = other_app_button(ui, t, req) || cancel_row(ui, t, req);
        }
    });
    finished
}

fn error(ui: &mut Ui, t: &Theme, e: &Option<String>) {
    if let Some(e) = e {
        ui.label(
            egui::RichText::new(e)
                .color(t.love)
                .font(crate::theme::font(W::Medium, 12.0)),
        );
    }
}

/// Esc or the button cancels. The asker gets "cancelled" and shows nothing.
fn cancel_row(ui: &mut Ui, t: &Theme, req: &mut Req) -> bool {
    if parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked()
        || ui.input(|i| i.key_pressed(Key::Escape))
    {
        req.answer(ipc::cancelled());
        return true;
    }
    false
}

/// Up, Down and Enter over a list of ids. Returns the picked id.
fn pick_list(
    ui: &mut Ui,
    t: &Theme,
    req: &mut Req,
    rows: &[(String, String, String)],
    height: f32,
) -> Option<String> {
    let (up, down, enter) = ui.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
        )
    });
    if !rows.is_empty() {
        if up {
            req.selected = req.selected.saturating_sub(1);
        }
        if down {
            req.selected = (req.selected + 1).min(rows.len() - 1);
        }
        req.selected = req.selected.min(rows.len() - 1);
    }
    let mut picked = None;
    egui::ScrollArea::vertical()
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (id, name, sub)) in rows.iter().enumerate() {
                let (rect, resp) =
                    parts::row(ui, t, Id::unique(("pick", id)), 48.0, i == req.selected);
                let p = ui.painter();
                let max = rect.width() - 30.0;
                parts::text(
                    p,
                    rect.left_center() + vec2(14.0, -8.0),
                    Align2::LEFT_CENTER,
                    &parts::fit(p, name, W::SemiBold, 14.0, max),
                    W::SemiBold,
                    14.0,
                    t.text,
                );
                parts::text(
                    p,
                    rect.left_center() + vec2(14.0, 10.0),
                    Align2::LEFT_CENTER,
                    &parts::fit(p, sub, W::Regular, 12.0, max),
                    W::Regular,
                    12.0,
                    t.subtle,
                );
                if resp.clicked() {
                    picked = Some(id.clone());
                }
                if i == req.selected && (up || down) {
                    resp.scroll_to_me(None);
                }
            }
        });
    if enter && picked.is_none() {
        picked = rows.get(req.selected).map(|r| r.0.clone());
    }
    picked
}

fn fill(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let Ask::Fill {
        origin,
        title,
        page,
        item_id,
        after,
        ..
    } = &req.ask
    else {
        return true;
    };
    let (origin, page, item_id, after) =
        (origin.clone(), page.clone(), item_id.clone(), after.clone());
    origin_header(ui, t, "Fill on", Icon::Globe, &origin, title);
    let Some(s) = app.session.as_ref() else {
        return false;
    };
    let rows: Vec<(String, String, String)> = requests::matches(s, &origin)
        .iter()
        .map(|e| {
            (
                e.row.id.clone(),
                e.data.name.clone(),
                super::subtitle(&e.data),
            )
        })
        .collect();
    if rows.is_empty() {
        parts::small(
            ui,
            t,
            "No login for exactly this site. Logins for other sites never show here.",
        );
    } else {
        parts::small(
            ui,
            t,
            "Each press fills the next step: username, password, then the code. Nothing is submitted.",
        );
    }
    let picked = pick_list(ui, t, req, &rows, ui.available_height() - 110.0);
    if let Some(id) = picked {
        let after = if item_id.as_deref() == Some(&id) {
            after.as_deref()
        } else {
            None
        };
        let mut answer = requests::fill_answer(s, &id, &origin, &page, after);
        if after.is_some() && answer.get("error").and_then(|e| e.as_str()) == Some(NOTHING_LEFT) {
            answer = requests::fill_answer(s, &id, &origin, &page, None);
        }
        req.answer(answer);
        return true;
    }
    ui.horizontal(|ui| {
        if parts::button(
            ui,
            t,
            "New login for this site",
            Btn::Secondary,
            Some(Icon::Plus),
        )
        .clicked()
        {
            req.ask = Ask::Save {
                origin: origin.clone(),
                title: String::new(),
                username: String::new(),
                password: String::new(),
            };
            req.name = host(&origin);
            req.saving = true;
        }
    });
    cancel_row(ui, t, req)
}

fn save(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let generate = matches!(req.ask, Ask::Generate { .. });
    let (origin, _) = context_line(&req.ask);
    origin_header(
        ui,
        t,
        if generate {
            "New password for"
        } else {
            "Save login for"
        },
        Icon::Globe,
        &origin,
        "",
    );
    let Some(s) = app.session.as_mut() else {
        return false;
    };
    let existing: Vec<(String, String, String)> = requests::matches(s, &origin)
        .iter()
        .map(|e| {
            (
                e.row.id.clone(),
                e.data.name.clone(),
                super::subtitle(&e.data),
            )
        })
        .collect();
    let w = ui.available_width();
    if !existing.is_empty() {
        parts::small(ui, t, "Save as");
        ui.horizontal_wrapped(|ui| {
            let kind = |on| if on { Btn::Primary } else { Btn::Secondary };
            if parts::button(ui, t, "New item", kind(req.target.is_none()), None).clicked() {
                req.target = None;
            }
            for (id, name, sub) in &existing {
                let label = format!("Update {name} ({sub})");
                if parts::button(ui, t, &label, kind(req.target.as_deref() == Some(id)), None)
                    .clicked()
                {
                    req.target = Some(id.clone());
                    if let Some(e) = s.entry(id)
                        && req.username.is_empty()
                    {
                        req.username = e.data.username.clone();
                    }
                }
            }
        });
    }
    if req.target.is_none() {
        parts::input_sized(
            ui,
            t,
            Id::unique("save-name"),
            &mut req.name,
            "Name",
            false,
            w,
            W::SemiBold,
        );
    }
    parts::input(
        ui,
        t,
        Id::unique("save-user"),
        &mut req.username,
        "Username or email",
        false,
        w,
    );
    ui.horizontal(|ui| {
        let pw: &mut String = &mut req.password;
        parts::input_sized(
            ui,
            t,
            Id::unique("save-pw"),
            pw,
            "Password",
            !req.reveal,
            w - 2.0 * 38.0,
            W::Mono,
        );
        if parts::icon_button(
            ui,
            t,
            if req.reveal { Icon::EyeOff } else { Icon::Eye },
            "Show",
        )
        .clicked()
        {
            req.reveal = !req.reveal;
        }
        if parts::icon_button(ui, t, Icon::Dice, "Generate again").clicked() {
            req.password = generate::password(req.recipe);
        }
    });
    if generate {
        let before = req.recipe;
        ui.horizontal(|ui| {
            parts::small(ui, t, "Length");
            ui.add(egui::Slider::new(&mut req.recipe.length, 12..=64));
            parts::switch(ui, t, &mut req.recipe.digits, "Digits");
            parts::switch(ui, t, &mut req.recipe.symbols, "Symbols");
        });
        if req.recipe != before {
            req.password = generate::password(req.recipe);
        }
        parts::small(
            ui,
            t,
            "Saved before it is filled, so a failed fill never loses it. The old password stays in history.",
        );
    }
    error(ui, t, &req.error);
    let mut finished = false;
    ui.horizontal(|ui| {
        let label = if generate { "Save and fill" } else { "Save" };
        let ok = !req.password.is_empty();
        let go = ui.add_enabled_ui(ok, |ui| parts::button(ui, t, label, Btn::Primary, Some(Icon::Check))).inner;
        if go.clicked() && ok {
            match save_login(s, req, &origin) {
                Ok(id) => {
                    let answer = if generate {
                        json!({ "ok": true, "itemId": id, "step": "password", "value": req.password.as_str(), "more": false })
                    } else {
                        json!({ "ok": true, "itemId": id })
                    };
                    req.answer(answer);
                    finished = true;
                }
                Err(e) => req.error = Some(e),
            }
        }
        if !finished {
            finished = cancel_row(ui, t, req);
        }
    });
    finished
}

fn save_login(s: &mut Session, req: &Req, origin: &str) -> Result<String, String> {
    match &req.target {
        Some(id) => {
            let mut d = s.entry(id).ok_or("That item is gone")?.data.clone();
            d.username = req.username.clone();
            match d.fields.iter_mut().find(|f| f.id == "password") {
                Some(f) => f.value = req.password.to_string(),
                None => d.fields.insert(
                    0,
                    Field::new("password", "Password", "secret", &req.password),
                ),
            }
            s.update(id, d)?;
            Ok(id.clone())
        }
        None => {
            let mut d = ItemData::new(Kind::Login);
            d.name = if req.name.trim().is_empty() {
                host(origin)
            } else {
                req.name.trim().to_string()
            };
            d.urls = vec![origin.to_string()];
            d.username = req.username.clone();
            d.fields[0].value = req.password.to_string();
            s.add(None, d)
        }
    }
}

fn run(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let Ask::Run { cwd, command, refs } = &req.ask else {
        return true;
    };
    let (cwd, command, refs) = (cwd.clone(), command.clone(), refs.clone());
    parts::heading(ui, t, "Allow this command to use secrets?", 18.0);
    parts::small(ui, t, "In folder");
    ui.label(
        egui::RichText::new(&cwd)
            .font(crate::theme::font(W::Mono, 13.0))
            .color(t.text),
    );
    parts::small(ui, t, "Command");
    egui::Frame::NONE
        .fill(t.surface)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(command.join(" "))
                    .font(crate::theme::font(W::MonoMedium, 14.0))
                    .color(t.text),
            );
        });
    let Some(s) = app.session.as_ref() else {
        return false;
    };
    let labels = requests::run_labels(s, &refs);
    parts::small(
        ui,
        t,
        &format!(
            "It gets {} secret(s). Output that shows one prints *** instead:",
            refs.len()
        ),
    );
    let mut ok = true;
    for (r, label) in &labels {
        match label {
            Ok(l) => {
                ui.label(
                    egui::RichText::new(l.to_string())
                        .font(crate::theme::font(W::Medium, 13.0))
                        .color(t.text),
                );
            }
            Err(e) => {
                ok = false;
                ui.label(
                    egui::RichText::new(format!("{r}: {e}"))
                        .font(crate::theme::font(W::Medium, 12.0))
                        .color(t.love),
                );
            }
        }
    }
    parts::switch(
        ui,
        t,
        &mut req.always,
        "Always allow this command in this folder",
    );
    let mut finished = false;
    ui.horizontal(|ui| {
        let allow = ui
            .add_enabled_ui(ok, |ui| {
                parts::button(ui, t, "Allow", Btn::Primary, Some(Icon::Terminal))
            })
            .inner;
        if ok && (allow.clicked() || ui.input(|i| i.key_pressed(Key::Enter))) {
            if req.always
                && let Err(e) = settings::allow_run(RunRule {
                    cwd: cwd.clone(),
                    command: command.clone(),
                    refs: refs.clone(),
                })
            {
                req.error = Some(e);
            }
            req.answer(requests::run_answer(s, &refs));
            finished = true;
        }
        if !finished
            && (parts::button(ui, t, "Deny", Btn::Ghost, None).clicked()
                || ui.input(|i| i.key_pressed(Key::Escape)))
        {
            req.answer(ipc::error("Denied in Secrets"));
            finished = true;
        }
    });
    finished
}

fn autotype(ui: &mut Ui, t: &Theme, app: &mut App, req: &mut Req) -> bool {
    let Ask::AutoType { window } = &req.ask else {
        return true;
    };
    let window = window.clone();
    let sub = if window.class.is_empty() {
        String::new()
    } else {
        format!("Window: {}", window.class)
    };
    origin_header(
        ui,
        t,
        "Type into",
        Icon::Terminal,
        if window.title.is_empty() {
            "the window you came from"
        } else {
            &window.title
        },
        &sub,
    );
    let search = parts::input(
        ui,
        t,
        Id::unique("type-search"),
        &mut req.search,
        "Search",
        false,
        ui.available_width(),
    );
    if req.opened.elapsed().as_millis() < 300 {
        search.request_focus();
    }
    let Some(s) = app.session.as_ref() else {
        return false;
    };
    let q = req.search.to_lowercase();
    let mut entries: Vec<_> = s
        .entries
        .iter()
        .filter(|e| {
            e.row.deleted_at.is_none()
                && e.data.kind() != Some(Kind::Note)
                && e.data.kind() != Some(Kind::Env)
        })
        .filter(|e| {
            q.is_empty()
                || e.data.name.to_lowercase().contains(&q)
                || e.data.username.to_lowercase().contains(&q)
        })
        .collect();
    entries.sort_by_key(|e| e.data.name.to_lowercase());
    let rows: Vec<(String, String, String)> = entries
        .iter()
        .map(|e| {
            (
                e.row.id.clone(),
                e.data.name.clone(),
                super::subtitle(&e.data),
            )
        })
        .collect();
    parts::small(
        ui,
        t,
        "Enter types the first step. Press the shortcut again in that window for the next one. Enter is never pressed for you.",
    );
    let picked = pick_list(ui, t, req, &rows, ui.available_height() - 60.0);
    let Some(id) = picked else {
        return cancel_row(ui, t, req);
    };
    let Some(e) = s.entry(&id) else { return false };
    let Some((step, more)) = requests::next_step(&e.data, &PageFields::default(), None) else {
        req.error = Some("This item has nothing to type".into());
        return false;
    };
    let value: Zeroizing<String> = requests::step_value(&e.data, step).unwrap_or_default();
    requests::remember_window(&window.address, &id, step, more);
    req.answer(json!({ "ok": true, "step": step }));
    if app.main_shown {
        type_now(window.address.clone(), value);
    } else if let Ok(mut later) = app.type_later.lock() {
        *later = Some((window.address.clone(), value));
    }
    true
}
