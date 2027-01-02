//! The Ctrl+K list: channels and people by name. "New message" shows only the people.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Key, Modifiers, Rect, Sense, TextEdit, Ui, Vec2, pos2, vec2};

use crate::client::Client;
use crate::theme::{Theme, W, font, parts};
use crate::views::{Action, dialog};

#[derive(Default)]
pub struct Palette {
    people: bool,
    query: String,
    index: usize,
}

impl Palette {
    /// Only the people, for a new direct message.
    pub fn people() -> Palette {
        Palette {
            people: true,
            ..Default::default()
        }
    }
}

struct Item {
    label: String,
    note: String,
    /// The color of a person's tile. Channels have none.
    person: Option<String>,
    unread: bool,
    action: Action,
}

fn items(c: &Client, s: &Palette) -> Vec<Item> {
    let q = s.query.trim().trim_start_matches(['#', '@']).to_lowercase();
    let hit = |name: &str| name.to_lowercase().contains(&q);
    let mut out: Vec<Item> = Vec::new();
    if !s.people {
        let mut rooms: Vec<_> = c.rooms.iter().filter(|r| hit(&c.room_title(r))).collect();
        rooms.sort_by_key(|r| (!r.unread, Some(&r.id) == c.room.as_ref()));
        for r in rooms {
            let who = r.people.iter().find(|p| **p != c.me).unwrap_or(&c.me);
            let who = c.member(who).filter(|_| r.name.is_empty());
            let person = r.direct.then(|| who.map_or(String::new(), |p| p.color.clone()));
            out.push(Item {
                label: c.room_title(r),
                note: String::new(),
                person,
                unread: r.unread,
                action: Action::Open(r.id.clone()),
            });
        }
        for l in c
            .all_rooms
            .iter()
            .filter(|l| !l.joined && !l.archived && !q.is_empty() && hit(&l.name))
        {
            out.push(Item {
                label: l.name.clone(),
                note: "Not joined".into(),
                person: None,
                unread: false,
                action: Action::Open(l.id.clone()),
            });
        }
    }
    for m in c
        .members
        .iter()
        .filter(|_| !c.space.personal())
        .filter(|m| hit(m.shown()) || hit(&m.email))
    {
        let known = c
            .rooms
            .iter()
            .any(|r| r.direct && r.people.iter().filter(|p| **p != c.me).eq([&m.id]));
        if !s.people && (known || q.is_empty() || m.id == c.me) {
            continue;
        }
        let label = if m.id == c.me {
            format!("{} (you)", m.shown())
        } else {
            m.shown().to_string()
        };
        out.push(Item {
            label,
            note: m.email.clone(),
            person: Some(m.color.clone()),
            unread: false,
            action: Action::Person(m.id.clone()),
        });
    }
    // A name that starts with the text goes before one that only contains it.
    out.sort_by_key(|i| !i.label.to_lowercase().starts_with(&q));
    out.truncate(9);
    out
}

pub fn show(ui: &Ui, t: &Theme, c: &Client, s: &mut Palette, actions: &mut Vec<Action>) {
    let mut list = items(c, s);
    let n = list.len();
    ui.input_mut(|i| {
        if n > 0 && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            s.index = (s.index + 1) % n;
        }
        if n > 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            s.index = (s.index + n - 1) % n;
        }
    });
    s.index = s.index.min(n.saturating_sub(1));
    let mut chosen = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)).then_some(s.index);
    dialog(ui, t, "palette", 560.0, actions, |ui, _| {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::hover());
            parts::icon(ui.painter(), r.center() - vec2(4.0, 0.0), parts::Icon::Search, 15.0, t.subtle);
            let hint = if s.people {
                "Who do you want to write to?"
            } else {
                match c.space.personal() {
                    true => "Jump to a chat",
                    false => "Jump to a channel or a person",
                }
            };
            let field = ui.add(
                TextEdit::singleline(&mut s.query)
                    .id(Id::unique("palette-field"))
                    .frame(eframe::egui::Frame::NONE)
                    .font(font(W::Medium, 16.0))
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
            field.request_focus();
            if field.changed() {
                s.index = 0;
            }
        });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if list.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
            parts::text(
                ui.painter(),
                r.left_center() + vec2(8.0, 0.0),
                Align2::LEFT_CENTER,
                "Nothing with this name.",
                W::Regular,
                13.0,
                t.muted,
            );
        }
        for (i, item) in list.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                s.index = i;
            }
            if i == s.index {
                ui.painter().rect_filled(r, CornerRadius::same(7), t.hl_med);
            }
            let at = pos2(r.min.x + 19.0, r.center().y);
            match &item.person {
                Some(color) => parts::avatar(
                    ui.painter(),
                    t,
                    Rect::from_center_size(at, Vec2::splat(22.0)),
                    &item.label,
                    parts::person_color(t, color),
                ),
                None => parts::icon(ui.painter(), at, parts::Icon::Hash, 14.0, t.subtle),
            }
            let weight = if item.unread { W::SemiBold } else { W::Medium };
            let label = parts::fit(ui.painter(), &item.label, weight, 14.0, r.width() * 0.6);
            let l = parts::text(
                ui.painter(),
                pos2(r.min.x + 40.0, r.center().y),
                Align2::LEFT_CENTER,
                &label,
                weight,
                14.0,
                t.text,
            );
            let note = parts::fit(ui.painter(), &item.note, W::Regular, 12.0, r.max.x - l.max.x - 24.0);
            parts::text(
                ui.painter(),
                pos2(r.max.x - 12.0, r.center().y),
                Align2::RIGHT_CENTER,
                &note,
                W::Regular,
                12.0,
                t.muted,
            );
            if item.unread {
                ui.painter().circle_filled(pos2(r.max.x - 16.0, r.center().y), 3.5, t.iris);
            }
            if resp.clicked() {
                chosen = Some(i);
            }
        }
    });
    if let Some(i) = chosen.filter(|i| *i < list.len()) {
        actions.push(Action::Close);
        actions.push(list.swap_remove(i).action);
    }
}
