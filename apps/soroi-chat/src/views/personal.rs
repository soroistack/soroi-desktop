use chrono::{Local, TimeZone};
use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

use crate::client::{Client, View};
use crate::model::{Ask, Quote, Room};
use crate::text;
use crate::theme::{Theme, W, motion, parts};
use crate::views::message::clock;
use crate::views::spaces::count;
use crate::views::{Action, dialog, field, line, primary_button};

fn when(at: i64) -> String {
    match Local.timestamp_millis_opt(at).single() {
        Some(d) if d.date_naive() == Local::now().date_naive() => clock(at),
        Some(d) => d.format("%-d %b").to_string(),
        None => String::new(),
    }
}

pub fn chat(ui: &mut Ui, t: &Theme, c: &Client, r: &Room) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), Id::unique(("chat-row", &r.id)), resp.hovered());
    let on = c.view == View::Room && c.room.as_ref() == Some(&r.id);
    let fill = if on { t.overlay } else { t.hl_low.gamma_multiply(hover) };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let title = c.room_title(r);
    let face = Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), Vec2::splat(32.0));
    parts::avatar(ui.painter(), t, face, &title, c.face(t, &r.name, &r.people));
    let (x, mut right) = (rect.min.x + 50.0, rect.max.x - 10.0);
    let (top, low) = (rect.min.y + 17.0, rect.min.y + 35.0);
    let weight = if r.unread { W::SemiBold } else { W::Medium };
    let mut name_end = right;
    if let Some(last) = &r.last {
        let time = when(last.at);
        let at = parts::text(
            ui.painter(),
            pos2(right, top),
            Align2::RIGHT_CENTER,
            &time,
            W::Regular,
            11.0,
            t.muted,
        );
        name_end = at.min.x - 8.0;
    }
    let name = parts::fit(ui.painter(), &title, weight, 13.5, name_end - x);
    parts::text(ui.painter(), pos2(x, top), Align2::LEFT_CENTER, &name, weight, 13.5, t.text);
    if r.unread {
        right -= count(ui, t, r.notices.max(1), pos2(right, low)) + 6.0;
    }
    if let Some(last) = &r.last {
        let said = text::preview(&last.body, &last.file, 80, &|id| c.name(id));
        let who = c.name(&last.author);
        let said = match () {
            _ if last.author == c.me => format!("You: {said}"),
            _ if !r.name.is_empty() => format!("{}: {said}", who.split(' ').next().unwrap_or_default()),
            _ => said,
        };
        let said = parts::fit(ui.painter(), &said, W::Regular, 12.0, right - x);
        let ink = if r.unread { t.text } else { t.subtle };
        parts::text(ui.painter(), pos2(x, low), Align2::LEFT_CENTER, &said, W::Regular, 12.0, ink);
    }
    resp
}

pub fn ask(ui: &mut Ui, t: &Theme, a: &Ask, actions: &mut Vec<Action>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(8), t.hl_low);
    let face = Rect::from_min_size(r.min + vec2(8.0, 10.0), Vec2::splat(32.0));
    parts::avatar(ui.painter(), t, face, &a.from, parts::person_color(t, &a.color));
    let x = r.min.x + 50.0;
    let note = match &a.group {
        Some(name) => format!("Invites you to {name}"),
        None => a.email.clone(),
    };
    let from = parts::fit(ui.painter(), &a.from, W::SemiBold, 13.5, r.max.x - 10.0 - x);
    let fitted = parts::fit(ui.painter(), &note, W::Regular, 12.0, r.max.x - 10.0 - x);
    parts::text(
        ui.painter(),
        pos2(x, r.min.y + 18.0),
        Align2::LEFT_CENTER,
        &from,
        W::SemiBold,
        13.5,
        t.text,
    );
    parts::text(
        ui.painter(),
        pos2(x, r.min.y + 35.0),
        Align2::LEFT_CENTER,
        &fitted,
        W::Regular,
        12.0,
        t.subtle,
    );
    ui.interact(r.with_max_y(r.min.y + 48.0), Id::unique(("ask", &a.id)), Sense::hover())
        .on_hover_text(note);
    let row = Rect::from_min_max(pos2(x, r.min.y + 52.0), r.max - vec2(8.0, 8.0));
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(Layout::left_to_right(eframe::egui::Align::Center)),
    );
    u.push_id(&a.id, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if parts::button(ui, t, "Accept", parts::Btn::Secondary, None).clicked() {
            actions.push(Action::Answer(a.clone(), true));
        }
        if parts::button(ui, t, "Decline", parts::Btn::Ghost, None).clicked() {
            actions.push(Action::Answer(a.clone(), false));
        }
    });
}

pub fn quote(ui: &Ui, t: &Theme, c: &Client, q: &Quote, rect: Rect, ground: eframe::egui::Color32) {
    let color = c.member(&q.author).map_or(t.iris, |p| parts::person_color(t, &p.color));
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 2.0, color);
    let x = rect.min.x + 12.0;
    let width = rect.max.x - x;
    let name = parts::fit(p, &c.name(&q.author), W::SemiBold, 12.0, width);
    let said = if q.deleted {
        "This message was deleted.".into()
    } else {
        text::preview(&q.body, &q.file, 200, &|id| c.name(id))
    };
    let said = parts::fit(p, &said, W::Regular, 12.5, width);
    let (top, low) = (rect.min.y + 9.0, rect.max.y - 9.0);
    parts::text(
        p,
        pos2(x, top),
        Align2::LEFT_CENTER,
        &name,
        W::SemiBold,
        12.0,
        t.readable(color, ground),
    );
    parts::text(p, pos2(x, low), Align2::LEFT_CENTER, &said, W::Regular, 12.5, t.subtle);
}

pub fn new_chat(ui: &Ui, t: &Theme, c: &Client, email: &mut String, actions: &mut Vec<Action>) {
    let mut send = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    dialog(ui, t, "new-chat", 420.0, actions, |ui, actions| {
        line(ui, "New chat", W::SemiBold, 20.0, t.text);
        line(
            ui,
            "Ask a person for a chat with their e-mail address. They see your name and your address.",
            W::Regular,
            13.0,
            t.subtle,
        );
        ui.add_space(8.0);
        let id = Id::unique("new-chat-email");
        field(ui, t, id, email, "kadri@example.com", false);
        if ui.memory(|m| m.focused().is_none()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.add_space(6.0);
        send |= primary_button(ui, t, "Send the request", ui.available_width()).clicked();
        if !c.asks.sent.is_empty() {
            ui.add_space(12.0);
            line(ui, "No answer yet", W::SemiBold, 12.0, t.subtle);
            for (id, email) in &c.asks.sent {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let fitted = parts::fit(ui.painter(), email, W::Regular, 13.0, r.width() - 40.0);
                parts::text(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    &fitted,
                    W::Regular,
                    13.0,
                    t.text,
                );
                let x = Rect::from_center_size(r.right_center() - vec2(14.0, 0.0), Vec2::splat(26.0));
                let take_back = parts::quiet_icon(ui, t, Id::unique(("withdraw", id)), x, parts::Icon::X);
                if take_back.on_hover_text("Take the request back").clicked() {
                    actions.push(Action::Withdraw(id.clone()));
                }
            }
        }
        ui.add_space(12.0);
        line(ui, "You make groups and invite links in the browser.", W::Regular, 12.0, t.muted);
    });
    if send && !email.trim().is_empty() {
        actions.push(Action::Close);
        actions.push(Action::Ask(email.trim().to_string()));
    }
}
