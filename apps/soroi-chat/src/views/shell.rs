//! Puts the sidebar, the open view and what floats over them together, and runs their actions.

use std::time::Duration;

use eframe::egui::{self, Align2, Id, Order, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Overlay};
use crate::backend::Write;
use crate::client::{Client, View};
use crate::model::Space;
use crate::signin;
use crate::text;
use crate::theme::{Theme, W, parts};
use crate::views::{Action, PickFor, channel, composer, connect, pages, palette, personal, picker, settings, sidebar, spaces, viewer};

/// Narrower windows show the sidebar only on demand.
const NARROW: f32 = 760.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let mut actions = Vec::new();
    let list = app.home.as_ref().map_or(&[][..], |h| &h.spaces);
    match &mut app.client {
        None if app.home.is_some() => {
            let problem = app.home.as_ref().and_then(|h| h.problem.as_deref());
            let note = problem.unwrap_or("Loading your chats…");
            parts::text(ui.painter(), full.center(), Align2::CENTER_CENTER, note, W::Regular, 13.5, t.muted);
        }
        None => {
            if connect::show(ui, t, &mut app.connect) {
                app.start_connect(ui.ctx());
            }
        }
        Some(c) => {
            let narrow = full.width() < NARROW;
            let mut main = full;
            if !narrow {
                app.sidebar = false;
                main.min.x += sidebar::WIDTH;
                let mut s = ui.new_child(UiBuilder::new().max_rect(full.with_max_x(main.min.x)));
                sidebar::show(&mut s, t, c, list, &mut actions);
            }
            let mut m = ui.new_child(UiBuilder::new().max_rect(main));
            match c.view {
                View::Room => channel::show(&mut m, t, c, narrow, &mut actions),
                View::Activity => pages::activity(&mut m, t, c, narrow, &mut actions),
                View::Browse => pages::browse(&mut m, t, c, narrow, &mut actions),
            }
            if app.sidebar {
                drawer(ui, t, c, list, full, &mut actions);
            }
            drop_hint(ui, t, c, main);
        }
    }
    overlay(ui, t, app, &mut actions);
    for a in actions {
        apply(ui.ctx(), app, a);
    }
    toast(ui.ctx(), t, app);
}

/// The sidebar over the open channel, in a narrow window.
fn drawer(ui: &Ui, t: &Theme, c: &Client, list: &[Space], full: Rect, actions: &mut Vec<Action>) {
    egui::Area::new(Id::unique("drawer"))
        .order(Order::Middle)
        .fixed_pos(full.min)
        .show(ui.ctx(), |ui| {
            let (r, resp) = ui.allocate_exact_size(full.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, t.shade(110));
            if resp.clicked() {
                actions.push(Action::ToggleSidebar);
            }
            let side = Rect::from_min_size(r.min, vec2(sidebar::WIDTH, r.height()));
            ui.interact(side, Id::unique("drawer-side"), Sense::click());
            let mut s = ui.new_child(UiBuilder::new().max_rect(side));
            sidebar::show(&mut s, t, c, list, actions);
        });
}

fn drop_hint(ui: &Ui, t: &Theme, c: &Client, main: Rect) {
    if c.view != View::Room || !c.can_write() || ui.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    ui.painter().rect_filled(main, 0.0, t.base.gamma_multiply(0.86));
    parts::text(
        ui.painter(),
        main.center(),
        Align2::CENTER_CENTER,
        "Drop the files to attach them",
        W::SemiBold,
        16.0,
        t.text,
    );
}

fn overlay(ui: &Ui, t: &Theme, app: &mut App, actions: &mut Vec<Action>) {
    let mut o = std::mem::replace(&mut app.overlay, Overlay::None);
    match (&mut o, app.client.as_mut()) {
        (Overlay::Settings, _) => {
            let (signed_out, feedback) = settings::show(ui, t, app.home.as_ref(), &mut app.settings, actions);
            if feedback {
                actions.push(Action::Close);
                app.bug.open();
            }
            if signed_out {
                return app.sign_out(ui.ctx());
            }
        }
        (Overlay::Theme(anchor), _) => settings::theme_menu(ui, t, *anchor, &mut app.settings, actions),
        (Overlay::Shortcuts, _) => settings::shortcuts(ui, t, actions),
        (Overlay::Spaces(anchor), Some(c)) => {
            if let Some(home) = &app.home {
                spaces::menu(ui, t, *anchor, home, &c.space.id, actions);
            }
        }
        (Overlay::NewChat(email), Some(c)) => personal::new_chat(ui, t, c, email, actions),
        (Overlay::Palette(p), Some(c)) => palette::show(ui, t, c, p, actions),
        (Overlay::Picker(p), Some(c)) => picker::show(ui, t, c, p, actions),
        (Overlay::Viewer(v), Some(c)) => viewer::show(ui, c, v, actions),
        (Overlay::NewRoom(n), Some(_)) => settings::new_room(ui, t, n, actions),
        (Overlay::Delete(id), Some(c)) => {
            let text = c.message(id).map_or(String::new(), |m| c.preview(m, 120));
            settings::delete(ui, t, id, &text, actions);
        }
        _ => {}
    }
    app.overlay = o;
}

fn open_overlay(ctx: &egui::Context, app: &mut App, o: Overlay) {
    // The field under it must not take the keys any more.
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    app.overlay = o;
}

pub fn apply(ctx: &egui::Context, app: &mut App, a: Action) {
    match a {
        Action::Settings => return open_overlay(ctx, app, Overlay::Settings),
        Action::Shortcuts => return open_overlay(ctx, app, Overlay::Shortcuts),
        Action::ThemeMenu(r) => return open_overlay(ctx, app, Overlay::Theme(r)),
        Action::Show(list, at) => return open_overlay(ctx, app, Overlay::Viewer(viewer::Viewer { list, at })),
        Action::Pick(target, r) => return open_overlay(ctx, app, Overlay::Picker(picker::Picker::new(target, r))),
        Action::Delete(id) => return open_overlay(ctx, app, Overlay::Delete(id)),
        Action::NewRoom => return open_overlay(ctx, app, Overlay::NewRoom(Default::default())),
        Action::NewDirect => {
            let personal = app.client.as_ref().is_some_and(|c| c.space.personal());
            let overlay = match personal {
                true => Overlay::NewChat(String::new()),
                false => Overlay::Palette(palette::Palette::people()),
            };
            return open_overlay(ctx, app, overlay);
        }
        Action::Spaces(r) => return open_overlay(ctx, app, Overlay::Spaces(r)),
        Action::Space(id) => return app.show_space(ctx, &id),
        Action::SignInAgain => {
            app.start_connect(ctx);
            return app.toast("Finish signing in in your browser. Your chats stay open here.");
        }
        Action::ToggleSidebar => {
            app.sidebar = !app.sidebar;
            return;
        }
        _ => {}
    }
    let Some(c) = app.client.as_mut() else {
        if matches!(a, Action::Close) {
            app.overlay = Overlay::None;
        }
        return;
    };
    match a {
        Action::Jump => {
            c.load(crate::backend::Load::AllRooms);
            open_overlay(ctx, app, Overlay::Palette(Default::default()));
        }
        Action::Close => {
            app.overlay = Overlay::None;
            if c.cursor.is_none() && c.view == View::Room {
                c.focus = c.key(c.thread.is_some());
            }
        }
        Action::Open(id) => {
            c.open_room(&id);
            app.sidebar = false;
        }
        Action::Thread(root) => {
            if let Some(room) = c.room.clone() {
                c.open_thread(&room, &root);
            }
        }
        Action::CloseThread => c.close_thread(),
        Action::Notice(room, Some(root)) => c.open_thread(&room, &root),
        Action::Notice(room, None) => c.open_room(&room),
        Action::Activity | Action::Browse => {
            c.show(if matches!(a, Action::Activity) {
                View::Activity
            } else {
                View::Browse
            });
            app.sidebar = false;
        }
        Action::Create(name, topic) => c.worker.write(Write::Create(name, topic)),
        Action::Join(id) => c.worker.write(Write::Join(id)),
        Action::Leave(id) => c.worker.write(Write::Leave(id)),
        Action::Ask(email) => c.worker.write(Write::Ask(email)),
        Action::Withdraw(id) => c.worker.write(Write::Withdraw(id)),
        Action::Answer(ask, yes) => c.worker.write(Write::Answer(ask, yes)),
        Action::Quote(id) => c.quote(&id),
        Action::Person(id) => c.worker.write(Write::OpenDirect(id)),
        Action::Send(key) => c.send(&key),
        Action::Retry(id) => c.retry(&id),
        Action::Discard(id) => c.pending.retain(|p| p.out.id != id),
        Action::Attach(key) => {
            if let Some(room) = c.room.clone() {
                c.worker.pick(room, key);
            }
        }
        Action::Picked(target, emoji) => {
            app.overlay = Overlay::None;
            match target {
                PickFor::Message(id) => {
                    c.react(&id, &emoji);
                    if c.cursor.is_none() {
                        c.focus = c.key(c.thread.is_some());
                    }
                }
                PickFor::Composer(key) => {
                    c.used(&emoji);
                    composer::insert(ctx, c, &key, &format!("{emoji} "));
                }
            }
        }
        Action::React(id, emoji) => c.react(&id, &emoji),
        Action::Edit(id) => c.start_edit(&id),
        Action::DeleteNow(id) => c.delete(&id),
        Action::Copy(id) => {
            if let Some(m) = c.message(&id) {
                let body = text::decode_mentions(&m.body, &|id| c.member(id).map(|p| p.label().to_string()));
                ctx.copy_text(body);
                app.toast("Copied.");
            }
        }
        Action::Cursor(up) => {
            // The arrow keys belong to the messages now, not to the text field.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            c.move_cursor(up);
        }
        Action::Writing => c.cursor = None,
        Action::Older => c.load_older(),
        Action::Link(href) => signin::open_url(&href),
        Action::File(f, save) => c.worker.open(f, save),
        _ => {}
    }
}

fn toast(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some((text, at)) = &app.toast else { return };
    let age = at.elapsed().as_secs_f32();
    if age > 4.0 {
        app.toast = None;
        return;
    }
    let screen = ctx.content_rect();
    let max = (screen.width() - 80.0).min(520.0);
    let galley = ctx.fonts_mut(|f| f.layout(text.clone(), crate::theme::font(W::Medium, 13.0), t.text, max));
    let size = galley.size() + vec2(32.0, 20.0);
    egui::Area::new(Id::unique("toast"))
        .order(Order::Tooltip)
        .fixed_pos(pos2(screen.center().x - size.x / 2.0, screen.min.y + 70.0))
        .show(ctx, |ui| {
            ui.set_opacity(((4.0 - age) / 0.3).min(1.0));
            parts::float_frame(t).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                ui.painter().galley(r.min, galley, t.text);
            });
        });
    ctx.request_repaint_after(Duration::from_millis(100));
}
