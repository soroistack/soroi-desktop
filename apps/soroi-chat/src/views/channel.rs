//! The open channel: its header, the messages, the composer, and the thread at the right.

use eframe::egui::{self, Align2, Id, Rect, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::backend::Load;
use crate::client::{Client, Open};
use crate::theme::{Theme, W, parts};
use crate::views::list::{self, List};
use crate::views::{Action, composer};

pub const HEADER: f32 = 56.0;
const THREAD: f32 = 400.0;
fn empty(ui: &Ui, t: &Theme, title: &str, note: &str) {
    let at = ui.max_rect().center();
    parts::text(
        ui.painter(),
        at - vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        title,
        W::SemiBold,
        15.0,
        t.text,
    );
    parts::text(
        ui.painter(),
        at + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        note,
        W::Regular,
        13.0,
        t.muted,
    );
}

fn rule(ui: &Ui, t: &Theme, r: Rect) {
    ui.painter()
        .hline(r.x_range(), r.max.y - 0.5, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
}

pub fn show(ui: &mut Ui, t: &Theme, c: &mut Client, narrow: bool, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    let Some(id) = c.room.clone() else {
        let note = match &c.error {
            Some(e) => ("The chats did not load.", e.as_str()),
            None if c.rooms_loaded && c.space.personal() => ("No chats yet", "Start one with the + button, next to Chats."),
            None if c.rooms_loaded => ("No channels yet", "Open All channels to join one or make a new one."),
            None => ("", "Loading chats…"),
        };
        empty(ui, t, note.0, note.1);
        return;
    };
    let covered = c.thread.is_some() && full.width() < THREAD + 420.0;
    let main = if c.thread.is_some() && !covered {
        full.with_max_x(full.max.x - THREAD)
    } else {
        full
    };
    if !covered {
        let mut u = ui.new_child(UiBuilder::new().max_rect(main));
        room(&mut u, t, c, &id, narrow, actions);
    }
    if c.thread.is_some() {
        let side = if covered { full } else { full.with_min_x(main.max.x) };
        let mut u = ui.new_child(UiBuilder::new().max_rect(side));
        ui.painter().vline(
            side.min.x + 0.5,
            side.y_range(),
            Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
        );
        thread(&mut u, t, c, narrow && covered, actions);
    }
}

fn header(ui: &mut Ui, t: &Theme, c: &Client, o: &Open, head: Rect, narrow: bool, actions: &mut Vec<Action>) {
    rule(ui, t, head);
    let mut x = head.min.x + 20.0;
    if narrow {
        let r = Rect::from_center_size(pos2(head.min.x + 28.0, head.center().y), vec2(32.0, 32.0));
        if parts::quiet_icon(ui, t, Id::unique("show-sidebar"), r, parts::Icon::Menu)
            .on_hover_text(if c.space.personal() { "Chats" } else { "Channels" })
            .clicked()
        {
            actions.push(Action::ToggleSidebar);
        }
        x = head.min.x + 54.0;
    }
    let Some(info) = &o.info else { return };
    let cy = head.center().y;
    let title = c.title(info.direct, &info.name, &info.people);
    if info.direct {
        let face = Rect::from_center_size(pos2(x + 13.0, cy), vec2(26.0, 26.0));
        parts::avatar(ui.painter(), t, face, &title, c.face(t, &info.name, &info.people));
        x += 36.0;
    } else {
        parts::icon(ui.painter(), pos2(x + 8.0, cy), parts::Icon::Hash, 16.0, t.subtle);
        x += 24.0;
    }
    let mut right = head.max.x - 16.0;
    if !info.direct && info.joined {
        let r = Rect::from_center_size(pos2(right - 16.0, cy), vec2(32.0, 32.0));
        let default = c.all_rooms.iter().any(|r| r.id == info.id && r.is_default) || info.name == "general";
        if !default {
            if parts::quiet_icon(ui, t, Id::unique("leave"), r, parts::Icon::SignOut)
                .on_hover_text("Leave the channel")
                .clicked()
            {
                actions.push(Action::Leave(info.id.clone()));
            }
            right -= 40.0;
        }
    }
    let title = parts::fit(ui.painter(), &title, W::SemiBold, 15.0, right - x);
    let r = parts::text(ui.painter(), pos2(x, cy), Align2::LEFT_CENTER, &title, W::SemiBold, 15.0, t.text);
    let topic = if info.direct && !info.name.is_empty() {
        c.title(true, "", &info.people)
    } else {
        info.topic.replace('\n', " ")
    };
    let room = right - r.max.x - 14.0;
    if !topic.is_empty() && room > 60.0 {
        let topic = parts::fit(ui.painter(), &topic, W::Regular, 13.0, room);
        parts::text(
            ui.painter(),
            pos2(r.max.x + 14.0, cy + 0.5),
            Align2::LEFT_CENTER,
            &topic,
            W::Regular,
            13.0,
            t.muted,
        );
    }
}

fn room(ui: &mut Ui, t: &Theme, c: &mut Client, id: &str, narrow: bool, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    let head = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
    let blank = Open::default();
    header(ui, t, c, c.open.get(id).unwrap_or(&blank), head, narrow, actions);

    let info = c.open.get(id).and_then(|o| o.info.clone());
    let foot = match &info {
        Some(i) if i.blocked.as_deref() == Some("mine") => Some(("You blocked this person. You can unblock them in the browser.", None)),
        Some(i) if i.blocked.is_some() => Some(("You cannot write in this chat now.", None)),
        Some(i) if i.archived => Some(("This channel is archived. You can read it, but not write.", None)),
        Some(i) if !i.joined && !i.direct => Some(("You are not in this channel yet.", Some("Join channel"))),
        _ => None,
    };
    let bottom = match foot {
        Some((text, button)) => {
            let r = Rect::from_min_max(pos2(full.min.x, full.max.y - 64.0), full.max);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(20.0, 14.0))));
            u.horizontal_centered(|ui| {
                ui.label(egui::RichText::new(text).font(crate::theme::font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(8.0);
                if button.is_some_and(|b| parts::button(ui, t, b, parts::Btn::Secondary, None).clicked()) {
                    actions.push(Action::Join(id.to_string()));
                }
            });
            r.min.y
        }
        None => {
            let name = info.as_ref().map_or(String::new(), |i| {
                if i.direct {
                    c.title(true, &i.name, &i.people)
                } else {
                    format!("#{}", i.name)
                }
            });
            composer::show(ui, t, c, id, &format!("Message {name}"), full, actions)
        }
    };
    let area = Rect::from_min_max(pos2(full.min.x, head.max.y), pos2(full.max.x, bottom));
    let mut u = ui.new_child(UiBuilder::new().max_rect(area));
    u.set_clip_rect(area.intersect(ui.clip_rect()));
    list(&mut u, t, c, id, actions);
}

fn list(ui: &mut Ui, t: &Theme, c: &mut Client, id: &str, actions: &mut Vec<Action>) {
    let Some(o) = c.open.get(id).filter(|o| o.loaded) else {
        match c.open.get(id).and_then(|o| o.error.as_deref()) {
            Some(e) => empty(ui, t, "The messages did not load.", e),
            None => empty(ui, t, "", "Loading messages…"),
        }
        return;
    };
    if o.list.is_empty() && c.pending.is_empty() {
        empty(ui, t, "No messages yet", "Write the first one.");
        return;
    }
    let messages = List {
        id,
        len: o.list.len(),
        get: &|i| &o.list[i],
        line: o.line,
        in_thread: false,
        older: o.older.is_some(),
        loading: o.older.is_some_and(|b| c.is_loading(&Load::Messages(id.to_string(), Some(b)))),
    };
    let above = {
        let mut rows = c.rows.borrow_mut();
        rows.at_bottom |= c.to_bottom;
        list::show(ui, t, c, &mut rows, &messages, actions);
        if rows.at_bottom { rows.first } else { 0 }
    };
    c.to_bottom = false;
    c.forget_above(id, above);
}

fn thread(ui: &mut Ui, t: &Theme, c: &mut Client, narrow: bool, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    let head = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
    rule(ui, t, head);
    parts::text(
        ui.painter(),
        pos2(head.min.x + 20.0, head.center().y),
        Align2::LEFT_CENTER,
        "Thread",
        W::SemiBold,
        15.0,
        t.text,
    );
    let close = Rect::from_center_size(pos2(head.max.x - 28.0, head.center().y), vec2(32.0, 32.0));
    let ic = if narrow { parts::Icon::Left } else { parts::Icon::X };
    if parts::quiet_icon(ui, t, Id::unique("close-thread"), close, ic)
        .on_hover_text("Close the thread (Esc)")
        .clicked()
    {
        actions.push(Action::CloseThread);
    }
    let Some(root) = c.thread.as_ref().map(|th| th.root.clone()) else {
        return;
    };
    let bottom = if c.can_write() {
        composer::show(ui, t, c, &root, "Reply", full, actions)
    } else {
        full.max.y
    };
    let area = Rect::from_min_max(pos2(full.min.x + 1.0, head.max.y), pos2(full.max.x, bottom));
    let mut u = ui.new_child(UiBuilder::new().max_rect(area));
    u.set_clip_rect(area.intersect(ui.clip_rect()));
    let Some(th) = &c.thread else { return };
    let Some(first) = &th.first else { return };
    let messages = List {
        id: &root,
        len: th.replies.len() + 1,
        get: &|i| if i == 0 { first } else { &th.replies[i - 1] },
        line: None,
        in_thread: true,
        older: false,
        loading: false,
    };
    list::show(&mut u, t, c, &mut c.thread_rows.borrow_mut(), &messages, actions);
}
