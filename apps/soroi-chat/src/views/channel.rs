//! The open channel: its header, the messages, the composer, and the thread at the right.

use std::hash::{DefaultHasher, Hash, Hasher};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use eframe::egui::{self, Align, Align2, Id, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, style::ScrollAnimation, vec2};

use crate::backend::Load;
use crate::client::{Client, Open};
use crate::model::Message;
use crate::theme::{Theme, W, parts};
use crate::views::message::{self, Item};
use crate::views::{Action, composer};

pub const HEADER: f32 = 56.0;
const THREAD: f32 = 400.0;
/// Messages of one person closer than this go under one name.
const TOGETHER: i64 = 5 * 60_000;

fn day(at: i64) -> Option<NaiveDate> {
    Local.timestamp_millis_opt(at).single().map(|d| d.date_naive())
}

fn day_label(d: NaiveDate) -> String {
    let today = Local::now().date_naive();
    match (today - d).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if d.year() == today.year() => d.format("%A, %-d %B").to_string(),
        _ => d.format("%-d %B %Y").to_string(),
    }
}

fn separator(ui: &mut Ui, t: &Theme, label: &str, new: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if new { 22.0 } else { 34.0 }), Sense::hover());
    let color = if new { t.readable(t.love, t.base) } else { t.muted };
    let line = if new {
        t.love.gamma_multiply(0.6)
    } else {
        t.hl_low.lerp_to_gamma(t.hl_med, 0.6)
    };
    let w = parts::text_size(ui.painter(), label, W::Medium, 11.5).x;
    let (left, right) = (r.min.x + 20.0, r.max.x - 20.0);
    let text = if new { right - w / 2.0 } else { r.center().x };
    ui.painter()
        .hline(left..=text - w / 2.0 - 12.0, r.center().y, Stroke::new(1.0, line));
    if !new {
        ui.painter()
            .hline(text + w / 2.0 + 12.0..=right, r.center().y, Stroke::new(1.0, line));
    }
    parts::text(
        ui.painter(),
        pos2(text, r.center().y),
        Align2::CENTER_CENTER,
        label,
        W::Medium,
        11.5,
        color,
    );
}

/// Everything that changes a row's height.
fn stamp(m: &Message, compact: bool, width: f32, c: &Client) -> u64 {
    let mut h = DefaultHasher::new();
    let failed = m
        .files
        .iter()
        .filter(|f| c.pictures.failed(&crate::backend::file_path(&f.id)))
        .count();
    (
        &m.body,
        m.edited,
        m.deleted,
        m.replies > 0,
        m.files.len(),
        m.reactions.len(),
        compact,
        width as i32,
        failed,
    )
        .hash(&mut h);
    (c.members.len(), c.emojis.len()).hash(&mut h);
    m.reactions.iter().for_each(|r| r.users.len().hash(&mut h));
    h.finish()
}

/// Draws a message, or keeps its place when it is outside the view.
fn row(ui: &mut Ui, t: &Theme, c: &Client, item: &Item, actions: &mut Vec<Action>) {
    let id = Id::unique(("height", item.in_thread, &item.m.id));
    let stamp = stamp(item.m, item.compact, ui.available_width(), c);
    let known: Option<(u64, f32)> = ui.data(|d| d.get_temp(id));
    let picked = c.cursor.as_ref().is_some_and(|k| k.id == item.m.id && k.thread == item.in_thread);
    if let Some((s, h)) = known
        && s == stamp
        && !picked
    {
        let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
        if !ui.is_rect_visible(r.expand(40.0)) {
            ui.allocate_exact_size(r.size(), Sense::hover());
            return;
        }
    }
    let top = ui.cursor().min;
    let h = message::show(ui, t, c, item, actions);
    ui.data_mut(|d| d.insert_temp(id, (stamp, h)));
    let seen = Id::unique("cursor-shown");
    if picked && ui.data(|d| d.get_temp::<String>(seen)).as_ref() != Some(&item.m.id) {
        ui.data_mut(|d| d.insert_temp(seen, item.m.id.clone()));
        let r = Rect::from_min_size(top, vec2(10.0, h)).expand(12.0);
        ui.scroll_to_rect_animation(r, None, ScrollAnimation::none());
    }
}

fn messages(ui: &mut Ui, t: &Theme, c: &Client, list: &[Message], line: Option<i64>, in_thread: bool, actions: &mut Vec<Action>) {
    let mut last: Option<(&Message, Option<NaiveDate>)> = None;
    let mut lined = false;
    for m in list {
        let d = day(m.at);
        let new_day = last.is_none_or(|(_, l)| l != d);
        if new_day && let Some(d) = d {
            separator(ui, t, &day_label(d), false);
        }
        let first_new = !lined && line.is_some_and(|l| m.seq > l) && m.author != c.me;
        lined |= first_new;
        // Without a read message above, the line would say nothing.
        let new = first_new && last.is_some();
        if new {
            separator(ui, t, "New", true);
        }
        let compact = !new_day
            && !new
            && last.is_some_and(|(l, _)| {
                l.author == m.author && l.bot == m.bot && l.via == m.via && !l.deleted && !m.deleted && m.at - l.at < TOGETHER
            });
        row(ui, t, c, &Item { m, compact, in_thread }, actions);
        last = Some((m, d));
    }
    let key = c.key(in_thread);
    for p in c
        .pending
        .iter()
        .filter(|p| p.out.parent == key.clone().filter(|_| in_thread) && Some(&p.out.room) == c.room.as_ref())
    {
        let compact = last.is_some_and(|(l, _)| l.author == c.me && p.at - l.at < TOGETHER && l.bot.is_none());
        message::pending(ui, t, c, p, compact, actions);
    }
}

/// Page Up and Page Down scroll the thread when it is open, else the channel.
fn page_keys(ui: &mut Ui) {
    let hit = |k: egui::Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let pages = f32::from(hit(egui::Key::PageUp)) - f32::from(hit(egui::Key::PageDown));
    if pages != 0.0 {
        ui.scroll_with_delta(vec2(0.0, pages * ui.clip_rect().height() * 0.85));
    }
}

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
            .on_hover_text("Channels")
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
        let who = info.people.iter().find(|p| **p != c.me).unwrap_or(&c.me);
        let color = c.member(who).map_or(t.iris, |p| parts::person_color(t, &p.color));
        parts::avatar(
            ui.painter(),
            t,
            Rect::from_center_size(pos2(x + 13.0, cy), vec2(26.0, 26.0)),
            &c.name(who),
            color,
        );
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
    let topic = info.topic.replace('\n', " ");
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
                    c.title(true, "", &i.people)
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
    let salt = Id::unique(("messages", id));
    let loading = o.older.is_some_and(|b| c.is_loading(&Load::Messages(id.to_string(), Some(b))));
    let height = ui.available_height();
    let mut area = ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .stick_to_bottom(true);
    if let Some(y) = ui.data_mut(|d| d.remove_temp::<f32>(salt.with("jump"))) {
        area = area.vertical_scroll_offset(y);
    }
    let out = area.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if c.thread.is_none() {
            page_keys(ui);
        }
        // A short list sits at the bottom, next to the composer.
        let before = ui.data(|d| d.get_temp::<f32>(salt.with("height"))).unwrap_or(0.0);
        ui.add_space((height - before).max(12.0));
        let top = ui.cursor().min.y;
        if loading {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            parts::text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Loading older messages…",
                W::Regular,
                12.0,
                t.muted,
            );
        }
        messages(ui, t, c, &o.list, o.line, false, actions);
        ui.add_space(8.0);
        let h = ui.cursor().min.y - top;
        if (h - before).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(salt.with("height"), h));
            ui.request_discard("the message list has a new height");
        }
        if c.to_bottom {
            ui.scroll_to_cursor_animation(Some(Align::BOTTOM), ScrollAnimation::none());
        }
        h
    });
    let grown = salt.with("last-height");
    let before = ui.data(|d| d.get_temp::<f32>(grown));
    ui.data_mut(|d| d.insert_temp(grown, out.inner));
    let near_top = out.state.clamped_offset().y < 300.0 && !c.to_bottom && o.older.is_some() && !loading;
    let grew = o.grew;
    if near_top {
        actions.push(Action::Older);
    }
    c.to_bottom = false;
    if grew {
        let y = out.state.clamped_offset().y + out.inner - before.unwrap_or(out.inner);
        ui.data_mut(|d| d.insert_temp(salt.with("jump"), y));
        ui.request_discard("older messages came in");
        if let Some(o) = c.open.get_mut(id) {
            o.grew = false;
        }
    }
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
    ScrollArea::vertical()
        .id_salt(("thread", &root))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut u, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            page_keys(ui);
            ui.add_space(8.0);
            let Some(first) = &th.first else { return };
            row(
                ui,
                t,
                c,
                &Item {
                    m: first,
                    compact: false,
                    in_thread: true,
                },
                actions,
            );
            if !th.replies.is_empty() {
                let label = if th.replies.len() == 1 {
                    "1 reply".into()
                } else {
                    format!("{} replies", th.replies.len())
                };
                separator(ui, t, &label, false);
            }
            let mut last: Option<&Message> = None;
            for m in &th.replies {
                let compact = last.is_some_and(|l| l.author == m.author && l.bot == m.bot && l.via == m.via && m.at - l.at < TOGETHER);
                row(
                    ui,
                    t,
                    c,
                    &Item {
                        m,
                        compact,
                        in_thread: true,
                    },
                    actions,
                );
                last = Some(m);
            }
            for p in c.pending.iter().filter(|p| p.out.parent.as_ref() == Some(&root)) {
                message::pending(
                    ui,
                    t,
                    c,
                    p,
                    last.is_some_and(|l| l.author == c.me && p.at - l.at < TOGETHER),
                    actions,
                );
            }
            ui.add_space(8.0);
        });
}
