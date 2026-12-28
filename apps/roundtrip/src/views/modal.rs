//! The dialogs: a shaded backdrop, a floating panel and its fields. Each one takes its own keys.

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Margin, Modifiers, Order, Rect, RichText,
    ScrollArea, Sense, Ui, pos2, vec2,
};

use super::{Field, PROMPT, at, field, link, prompt, row_fill};
use crate::app::{Act, App, Modal};
use crate::keys::GROUPS;
use crate::model::Server;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    // The dialog is out of the app while it draws, so its buttons can change the app.
    let Some(mut modal) = app.modal.take() else { return };
    let press = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if press(Key::Escape) {
        return;
    }
    let mut keep = true;
    let width = match &modal {
        Modal::Keys => 720.0,
        Modal::UpToDate => 560.0,
        Modal::Servers { .. } => 520.0,
        _ => 460.0,
    };
    let outside = panel(ctx, t, width, |ui| {
        keep = match &mut modal {
            Modal::Projects { query, at } => projects(ui, t, app, query, at),
            Modal::Servers { old, name, url, live } => servers(ui, t, app, old, name, url, live),
            Modal::UpToDate => up_to_date(ui, t, app),
            Modal::Live(act) => live(ui, t, app, act),
            Modal::SaveCase { name } => save_case(ui, t, app, name),
            Modal::Import { from } => import(ui, t, app, from),
            Modal::Forget { id, name } => forget(ui, t, app, id, name),
            Modal::Keys => {
                keys(ui, t);
                !press(Key::Questionmark) && !press(Key::F1)
            }
        };
    });
    // A new dialog may have opened from this one.
    if keep && !outside && app.modal.is_none() {
        app.modal = Some(modal);
    }
}

/// Returns true when the person clicked next to the panel.
fn panel(ctx: &egui::Context, t: &Theme, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let screen = ctx.content_rect();
    let shade = egui::Area::new(Id::unique("modal-shade")).order(Order::Middle).fixed_pos(screen.min);
    let outside = shade.show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(120));
        resp.clicked()
    });
    let width = width.min(screen.width() - 80.0);
    egui::Area::new(Id::unique("modal")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0)).show(
        ctx,
        |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(width);
                // Without it a list can only get as high as the last dialog was.
                ui.set_max_height(screen.height() - 140.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                add(ui);
            });
        },
    );
    outside.inner
}

fn heading(ui: &mut Ui, t: &Theme, title: &str) {
    let g = parts::wrapped(ui.painter(), title, W::Bold, 16.0, t.text, ui.available_width(), 3);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
    ui.add_space(10.0);
}

fn words(ui: &mut Ui, t: &Theme, text: &str) {
    let c = t.subtle.lerp_to_gamma(t.text, 0.35);
    let g = parts::wrapped(ui.painter(), text, W::Medium, 13.0, c, ui.available_width(), 16);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, c);
}

/// Buttons from the right edge, first one rightmost.
fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(20.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui);
    });
}

/// A field that has the focus when the dialog opens.
fn input(ui: &mut Ui, t: &Theme, id: &str, text: &mut String, hint: &str, ic: Option<Icon>, first: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let resp = field(ui, t, r, Id::unique(id), text, Field { hint, icon: ic, ..Field::default() });
    if first && ui.memory(|m| m.focused().is_none()) {
        resp.request_focus();
    }
    resp.changed()
}

fn projects(ui: &mut Ui, t: &Theme, app: &mut App, query: &mut String, sel: &mut usize) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, "Projects");
    let q = query.to_lowercase();
    let list: Vec<(String, String)> =
        app.projects.iter().filter(|p| p.1.to_lowercase().contains(q.trim())).cloned().collect();
    let press = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if press(Key::ArrowDown) {
        *sel += 1;
    } else if press(Key::ArrowUp) {
        *sel = sel.saturating_sub(1);
    }
    *sel = (*sel).min(list.len().saturating_sub(1));
    if input(ui, t, "projects", query, "Find a project", Some(Icon::Search), true) {
        *sel = 0;
    }
    ui.add_space(8.0);
    let mut hit = list.get(*sel).filter(|_| enter).map(|p| p.0.clone());
    let mut forget = None;
    let w = ui.available_width();
    ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for (i, (id, name)) in list.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            row_fill(ui, t, r, &resp, i == *sel);
            let left = pos2(r.min.x + 14.0, r.center().y);
            parts::cut(ui.painter(), left, name, W::Medium, 13.5, t.text, w - 70.0);
            let on = app.project.as_ref().is_some_and(|p| p.id == *id);
            let b = Rect::from_center_size(pos2(r.max.x - 20.0, r.center().y), vec2(28.0, 28.0));
            let over = ui.rect_contains_pointer(r);
            if over && !app.demo {
                let bin = at(ui, b, ("forget", id), |ui| parts::icon_button(ui, t, Icon::Trash, 28.0));
                if bin.on_hover_text("Forget this project").clicked() {
                    forget = Some(Modal::Forget { id: id.clone(), name: name.clone() });
                }
            } else if on {
                parts::icon(ui.painter(), b.center(), Icon::Check, 14.0, t.readable(t.iris, t.overlay));
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                hit = Some(id.clone());
            }
        }
    });
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        if link(ui, t, "Copy the prompt for a new project", 12.5, W::SemiBold).clicked() {
            app.copy(PROMPT, "the prompt");
        }
        if link(ui, t, "Import OpenAPI", 12.5, W::SemiBold).clicked() {
            app.modal = Some(Modal::Import { from: String::new() });
        }
    });
    if forget.is_some() {
        app.modal = forget;
    }
    if let Some(id) = hit.filter(|_| app.modal.is_none()) {
        app.open(&id);
        return false;
    }
    true
}

fn servers(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    old: &mut Option<String>,
    name: &mut String,
    url: &mut String,
    live: &mut bool,
) -> bool {
    heading(ui, t, "Servers");
    let Some(p) = &app.project else { return false };
    let all = p.local.all_servers(&p.api);
    let own: Vec<String> = p.local.servers.iter().map(|s| s.name.clone()).collect();
    let current = app.server().map(|s| s.name);
    let w = ui.available_width();
    let (mut pick, mut remove) = (None, None);
    ScrollArea::vertical().max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
        for s in &all {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
            let on = current.as_ref() == Some(&s.name);
            row_fill(ui, t, r, &resp, on);
            let y = r.center().y;
            let c = if on { t.readable(t.iris, t.overlay) } else { t.muted };
            parts::icon(ui.painter(), pos2(r.min.x + 20.0, y), if on { Icon::Check } else { Icon::Globe }, 15.0, c);
            let x = r.min.x + 40.0;
            let n = parts::cut(ui.painter(), pos2(x, y - 8.0), &s.name, W::SemiBold, 13.0, t.text, w - 140.0);
            if s.live {
                let c = t.readable(t.love, t.overlay);
                parts::text(
                    ui.painter(),
                    pos2(n.max.x + 8.0, y - 7.5),
                    Align2::LEFT_CENTER,
                    "Live",
                    W::SemiBold,
                    11.5,
                    c,
                );
            }
            parts::cut(ui.painter(), pos2(x, y + 9.0), &s.url, W::Mono, 11.5, t.subtle, w - 120.0);
            let b = Rect::from_center_size(pos2(r.max.x - 20.0, y), vec2(28.0, 28.0));
            let edit = at(ui, b, ("edit", &s.name), |ui| parts::icon_button(ui, t, Icon::Edit, 28.0));
            if edit.on_hover_text("Change the address on this computer").clicked() {
                (*old, *name, *url, *live) = (Some(s.name.clone()), s.name.clone(), s.url.clone(), s.live);
            }
            if own.contains(&s.name) {
                let b = b.translate(vec2(-32.0, 0.0));
                let tip = if app_has(app, &s.name) { "Back to the described address" } else { "Remove" };
                let bin = at(ui, b, ("remove", &s.name), |ui| parts::icon_button(ui, t, Icon::Trash, 28.0));
                if bin.on_hover_text(tip).clicked() {
                    remove = Some(s.name.clone());
                }
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                pick = Some(s.name.clone());
            }
        }
    });
    ui.add_space(16.0);
    let title = old.as_ref().map_or("Add a server".to_string(), |o| format!("Change {o}"));
    super::para(ui, &title, W::SemiBold, 13.0, t.text, 1);
    ui.add_space(8.0);
    if old.is_none() {
        input(ui, t, "server-name", name, "Name, like Staging", None, false);
        ui.add_space(8.0);
    }
    input(ui, t, "server-url", url, "http://localhost:3000", None, all.is_empty());
    ui.add_space(10.0);
    if parts::check(ui, t, *live, "It has real users. Ask before a call changes data there") {
        *live = !*live;
    }
    let full = match url.trim().trim_end_matches('/') {
        u if u.is_empty() || u.contains("://") => u.to_string(),
        u if u.starts_with("localhost") || u.starts_with("127.") => format!("http://{u}"),
        u => format!("https://{u}"),
    };
    let host = !crate::http::host(&full).is_empty() && !full.contains(char::is_whitespace);
    let ready = !name.trim().is_empty() && host && full.starts_with("http");
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let (mut go, mut close) = (enter, false);
    buttons(ui, |ui| {
        ui.add_enabled_ui(ready, |ui| {
            let label = if old.is_some() { "Save" } else { "Add" };
            go |= parts::button(ui, t, label, Btn::Primary, None, Some("Enter")).clicked();
        });
        close = parts::button(ui, t, "Close", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go && ready {
        let s = Server { name: name.trim().into(), url: full, live: *live };
        let n = s.name.clone();
        app.change_local(|l| {
            l.servers.retain(|x| x.name != s.name);
            l.servers.push(s);
        });
        app.use_server(&n);
        return false;
    }
    if let Some(n) = remove {
        app.change_local(|l| l.servers.retain(|x| x.name != n));
        app.use_server(&current.unwrap_or_default());
    } else if let Some(n) = pick.filter(|_| old.is_none()) {
        app.use_server(&n);
        return false;
    }
    !close
}

/// The description names this server.
fn app_has(app: &App, name: &str) -> bool {
    app.project.as_ref().is_some_and(|p| p.api.servers.iter().any(|s| s.name == name))
}

const HOOK: &str = "Add a Stop hook to my Claude Code user settings that runs `roundtrip --hook`. It asks you to \
update Roundtrip when you changed route files.";

fn up_to_date(ui: &mut Ui, t: &Theme, app: &mut App) -> bool {
    let files = app.project.as_ref().map(|p| p.changed.clone()).unwrap_or_default();
    let w = ui.available_width();
    if files.is_empty() {
        heading(ui, t, "Up to date with the code");
        words(ui, t, "No route file changed since your agent wrote this description.");
    } else {
        heading(ui, t, "The code changed");
        words(ui, t, "These files changed after your agent wrote the description:");
        ui.add_space(10.0);
        ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            for f in &files {
                let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                parts::cut(ui.painter(), r.left_center(), f, W::Mono, 12.0, t.text, w);
            }
        });
        ui.add_space(12.0);
        let r = Rect::from_min_size(ui.cursor().min, vec2(w, 0.0));
        let text = "Update this project's API in Roundtrip. Run `roundtrip --check`, read those files and save what \
                    changed. `roundtrip --guide` has the format.";
        let h = prompt(ui, t, app, r, text, "update-prompt");
        ui.allocate_exact_size(vec2(w, h), Sense::hover());
    }
    ui.add_space(20.0);
    super::para(ui, "Let it happen by itself", W::SemiBold, 13.0, t.text, 1);
    ui.add_space(6.0);
    words(ui, t, "With this hook Claude Code updates the page each time it changes an endpoint. You do this once.");
    ui.add_space(10.0);
    let r = Rect::from_min_size(ui.cursor().min, vec2(w, 0.0));
    let h = prompt(ui, t, app, r, HOOK, "hook-prompt");
    ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let mut keep = true;
    buttons(ui, |ui| {
        keep = !parts::button(ui, t, "Close", Btn::Secondary, None, Some("Esc")).clicked();
    });
    keep
}

fn live(ui: &mut Ui, t: &Theme, app: &mut App, act: &Act) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let s = app.server();
    let (name, url) = s.map(|s| (s.name, s.url)).unwrap_or_default();
    heading(ui, t, &format!("Send this to {name}?"));
    let what = match act {
        Act::Send => "This call changes",
        Act::Cases => "These calls change",
        Act::Flow => "This flow changes",
    };
    words(ui, t, &format!("{what} data on {}, a server with real users.", crate::http::host(&url)));
    let (mut go, mut keep) = (enter, true);
    buttons(ui, |ui| {
        go |= parts::button(ui, t, "Send it", Btn::Danger, None, Some("Enter")).clicked();
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go {
        app.go(act.clone());
        return false;
    }
    keep
}

fn save_case(ui: &mut Ui, t: &Theme, app: &mut App, name: &mut String) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, "Save this input");
    let status = app.answer().and_then(|a| a.status());
    let expect = status.map_or("It will expect 200.".into(), |s| format!("It will expect {s}, like the last answer."));
    words(ui, t, &expect);
    ui.add_space(12.0);
    input(ui, t, "case", name, "What it tries, like: No phone number", None, true);
    let taken = app.endpoint().is_some_and(|e| e.cases.iter().any(|c| c.name == name.trim()));
    if taken {
        ui.add_space(6.0);
        words(ui, t, "There is a case with this name already.");
    }
    let ready = !name.trim().is_empty() && !taken;
    let (mut go, mut keep) = (enter, true);
    buttons(ui, |ui| {
        ui.add_enabled_ui(ready, |ui| {
            go |= parts::button(ui, t, "Save", Btn::Primary, None, Some("Enter")).clicked();
        });
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go && ready {
        app.save_case(name.trim());
        return false;
    }
    keep
}

fn import(ui: &mut Ui, t: &Theme, app: &mut App, from: &mut String) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, "Import OpenAPI");
    words(ui, t, "An address or a file with OpenAPI 3 in JSON. You can also drop the file on the window.");
    ui.add_space(12.0);
    input(ui, t, "import", from, "http://localhost:8000/openapi.json", None, true);
    let ready = !from.trim().is_empty();
    let (mut go, mut keep) = (enter, true);
    buttons(ui, |ui| {
        ui.add_enabled_ui(ready, |ui| {
            go |= parts::button(ui, t, "Import", Btn::Primary, None, Some("Enter")).clicked();
        });
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go && ready {
        app.import(from);
        return false;
    }
    keep
}

fn forget(ui: &mut Ui, t: &Theme, app: &mut App, id: &str, name: &str) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, &format!("Forget {name}?"));
    words(ui, t, "This deletes its description, your cases and your values from Roundtrip. The code stays as it is.");
    let (mut go, mut keep) = (enter, true);
    buttons(ui, |ui| {
        go |= parts::button(ui, t, "Forget", Btn::Danger, None, Some("Enter")).clicked();
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go {
        app.forget(id);
        return false;
    }
    keep
}

fn keys(ui: &mut Ui, t: &Theme) {
    ui.label(RichText::new("Keys").font(font(W::Bold, 16.0)).color(t.text));
    ui.add_space(6.0);
    let w = ui.available_width();
    let columns: &[&[usize]] = if w < 600.0 { &[&[0, 1]] } else { &[&[0], &[1]] };
    let gap = 30.0;
    let col = (w + gap) / columns.len() as f32 - gap;
    let height = |g: &[usize]| g.iter().map(|&i| 38.0 + GROUPS[i].1.len() as f32 * 23.0).sum::<f32>();
    ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        let h = columns.iter().map(|g| height(g)).fold(0.0, f32::max);
        let (body, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let p = ui.painter();
        for (i, groups) in columns.iter().enumerate() {
            let x = body.min.x + i as f32 * (col + gap);
            let mut y = body.min.y;
            for &g in *groups {
                let (name, keys) = GROUPS[g];
                parts::text(p, pos2(x, y + 24.0), Align2::LEFT_CENTER, name, W::Bold, 12.0, t.subtle);
                y += 38.0;
                for (k, what) in keys {
                    let c = y + 11.0;
                    let ink = t.readable(t.iris, t.overlay);
                    parts::text(p, pos2(x, c), Align2::LEFT_CENTER, k, W::MonoMedium, 11.5, ink);
                    parts::cut(p, pos2(x + 112.0, c), what, W::Medium, 12.5, t.text, col - 112.0);
                    y += 23.0;
                }
            }
        }
    });
}
