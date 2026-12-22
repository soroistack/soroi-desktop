//! Activity and All channels: the two lists that take the place of a channel.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};

use crate::backend::Load;
use crate::client::Client;
use crate::theme::{Theme, W, motion, parts};
use crate::views::channel::HEADER;
use crate::views::{Action, message::moment};

fn page(
    ui: &mut Ui,
    t: &Theme,
    title: &str,
    narrow: bool,
    actions: &mut Vec<Action>,
    button: Option<(&str, Action)>,
    add: impl FnOnce(&mut Ui, &mut Vec<Action>),
) {
    let full = ui.max_rect();
    let head = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
    ui.painter().hline(
        head.x_range(),
        head.max.y - 0.5,
        Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
    );
    let mut x = head.min.x + 20.0;
    if narrow {
        let r = Rect::from_center_size(pos2(head.min.x + 28.0, head.center().y), Vec2::splat(32.0));
        if parts::quiet_icon(ui, t, Id::unique("show-sidebar"), r, parts::Icon::Menu)
            .on_hover_text("Channels")
            .clicked()
        {
            actions.push(Action::ToggleSidebar);
        }
        x += 34.0;
    }
    parts::text(
        ui.painter(),
        pos2(x, head.center().y),
        Align2::LEFT_CENTER,
        title,
        W::SemiBold,
        15.0,
        t.text,
    );
    if let Some((label, action)) = button {
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(head.shrink2(vec2(16.0, 13.0)))
                .layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center)),
        );
        if parts::button(&mut u, t, label, parts::Btn::Secondary, Some(parts::Icon::Plus)).clicked() {
            actions.push(action);
        }
    }
    let area = Rect::from_min_max(pos2(full.min.x, head.max.y), full.max);
    let mut u = ui.new_child(UiBuilder::new().max_rect(area));
    ScrollArea::vertical()
        .id_salt(title)
        .auto_shrink([false, false])
        .show(&mut u, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(8.0);
            add(ui, actions);
            ui.add_space(12.0);
        });
}

fn note(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, s, W::Regular, 13.0, t.muted);
}

/// One row of a list: the full width with a rounded fill under the pointer.
fn row(ui: &mut Ui, t: &Theme, id: Id, h: f32) -> (Rect, eframe::egui::Response) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let r = r.shrink2(vec2(10.0, 0.0));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), id, resp.hovered() || resp.has_focus());
    ui.painter().rect_filled(r, CornerRadius::same(8), t.hl_low.gamma_multiply(hover));
    (r, resp)
}

pub fn activity(ui: &mut Ui, t: &Theme, c: &Client, narrow: bool, actions: &mut Vec<Action>) {
    page(ui, t, "Activity", narrow, actions, None, |ui, actions| {
        if c.activity.is_empty() {
            let s = if c.is_loading(&Load::Activity) {
                "Loading…"
            } else {
                "Mentions, direct messages and replies to you show up here."
            };
            return note(ui, t, s);
        }
        for n in &c.activity {
            let m = &n.message;
            let (r, resp) = row(ui, t, Id::unique(("notice", &m.id)), 58.0);
            let name = c.author(m);
            let color = c.member(&m.author).map_or(t.iris, |p| parts::person_color(t, &p.color));
            let face = Rect::from_center_size(pos2(r.min.x + 27.0, r.center().y), Vec2::splat(34.0));
            parts::avatar(ui.painter(), t, face, &name, color);
            let x = r.min.x + 56.0;
            let when = moment(m.at);
            let w = parts::text(
                ui.painter(),
                pos2(r.max.x - 12.0, r.min.y + 19.0),
                Align2::RIGHT_CENTER,
                &when,
                W::Regular,
                11.5,
                t.muted,
            )
            .width();
            let a = parts::text(
                ui.painter(),
                pos2(x, r.min.y + 19.0),
                Align2::LEFT_CENTER,
                &name,
                W::SemiBold,
                13.5,
                t.text,
            );
            let what = if n.direct {
                "sent you a message".to_string()
            } else if n.mentioned {
                format!("mentioned you in #{}", n.room_name)
            } else {
                format!("replied in a thread in #{}", n.room_name)
            };
            let what = parts::fit(ui.painter(), &what, W::Regular, 13.0, r.max.x - 24.0 - w - a.max.x);
            parts::text(
                ui.painter(),
                pos2(a.max.x + 6.0, r.min.y + 19.0),
                Align2::LEFT_CENTER,
                &what,
                W::Regular,
                13.0,
                t.subtle,
            );
            let text = parts::fit(ui.painter(), &c.preview(m, 300), W::Regular, 13.0, r.max.x - x - 12.0);
            parts::text(
                ui.painter(),
                pos2(x, r.min.y + 39.0),
                Align2::LEFT_CENTER,
                &text,
                W::Regular,
                13.0,
                t.muted,
            );
            if resp.clicked() {
                actions.push(Action::Notice(m.room.clone(), m.parent.clone()));
            }
        }
    });
}

pub fn browse(ui: &mut Ui, t: &Theme, c: &Client, narrow: bool, actions: &mut Vec<Action>) {
    page(
        ui,
        t,
        "All channels",
        narrow,
        actions,
        Some(("New channel", Action::NewRoom)),
        |ui, actions| {
            if c.all_rooms.is_empty() {
                return note(
                    ui,
                    t,
                    if c.is_loading(&Load::AllRooms) {
                        "Loading…"
                    } else {
                        "No channels yet."
                    },
                );
            }
            for l in &c.all_rooms {
                let (r, resp) = row(ui, t, Id::unique(("listed", &l.id)), 52.0);
                let mut right = r.max.x - 12.0;
                if !l.joined && !l.archived {
                    let mut u = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_max(pos2(right - 90.0, r.center().y - 14.5), pos2(right, r.max.y)))
                            .layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Min)),
                    );
                    let b = parts::button(&mut u, t, "Join", parts::Btn::Secondary, None);
                    right = b.rect.min.x - 12.0;
                    if b.clicked() {
                        actions.push(Action::Join(l.id.clone()));
                    }
                }
                let state = match (l.archived, l.joined) {
                    (true, _) => "Archived".to_string(),
                    (_, true) => format!("Joined, {}", people(l.members)),
                    _ => people(l.members),
                };
                let w = parts::text(
                    ui.painter(),
                    pos2(right, r.center().y),
                    Align2::RIGHT_CENTER,
                    &state,
                    W::Regular,
                    12.0,
                    t.muted,
                )
                .width();
                parts::icon(
                    ui.painter(),
                    pos2(r.min.x + 20.0, r.min.y + 18.0),
                    parts::Icon::Hash,
                    14.0,
                    t.subtle,
                );
                let max = right - w - r.min.x - 56.0;
                let name = parts::fit(ui.painter(), &l.name, W::SemiBold, 13.5, max);
                parts::text(
                    ui.painter(),
                    pos2(r.min.x + 38.0, r.min.y + 18.0),
                    Align2::LEFT_CENTER,
                    &name,
                    W::SemiBold,
                    13.5,
                    t.text,
                );
                let topic = if l.topic.is_empty() { "No topic" } else { &l.topic };
                let topic = parts::fit(ui.painter(), &topic.replace('\n', " "), W::Regular, 12.5, max);
                parts::text(
                    ui.painter(),
                    pos2(r.min.x + 38.0, r.min.y + 36.0),
                    Align2::LEFT_CENTER,
                    &topic,
                    W::Regular,
                    12.5,
                    t.muted,
                );
                if resp.clicked() {
                    actions.push(Action::Open(l.id.clone()));
                }
            }
        },
    );
}

fn people(n: u32) -> String {
    if n == 1 { "1 person".into() } else { format!("{n} people") }
}
