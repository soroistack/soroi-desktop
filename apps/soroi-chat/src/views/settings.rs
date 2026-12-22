//! Settings, the theme menu, the list of shortcuts and the small dialogs.

use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::client::Client;
use crate::settings::Settings;
use crate::theme::{Choice, Palette, Theme, W, motion, parts};
use crate::views::{Action, dialog, field, kbd, line, mod_key, primary_button};

/// Returns true when the person wants to disconnect.
pub fn show(ui: &Ui, t: &Theme, c: Option<&mut Client>, s: &mut Settings, actions: &mut Vec<Action>) -> bool {
    let mut disconnect = false;
    dialog(ui, t, "settings", 440.0, actions, |ui, actions| {
        line(ui, "Settings", W::SemiBold, 20.0, t.text);
        ui.add_space(10.0);
        let mut on = s.notifications;
        if switch(ui, t, &mut on, "Notifications", "For mentions and direct messages, while Chat runs") {
            s.notifications = on;
            s.save();
        }
        ui.add_space(12.0);
        line(ui, "Soroi account", W::SemiBold, 12.0, t.subtle);
        match c.as_ref().and_then(|c| c.account.as_ref()) {
            Some(a) => {
                let workspace = if a.workspace.is_empty() { "your workspace" } else { &a.workspace };
                line(ui, &format!("Connected to {workspace} as {}.", a.email), W::Medium, 13.0, t.text);
                line(ui, &a.server, W::Mono, 12.0, t.muted);
                ui.add_space(8.0);
                disconnect = parts::button(ui, t, "Disconnect", parts::Btn::Secondary, Some(parts::Icon::SignOut))
                    .on_hover_text("Forgets the account and the pictures saved on this computer")
                    .clicked();
            }
            None if c.is_some() => line(ui, "Demo chats, kept in memory.", W::Medium, 13.0, t.text),
            None => line(ui, "Not connected.", W::Medium, 13.0, t.text),
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Keyboard shortcuts", parts::Btn::Ghost, None).clicked() {
                actions.push(Action::Shortcuts);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if parts::button(ui, t, "Close", parts::Btn::Ghost, None).clicked() {
                    actions.push(Action::Close);
                }
            });
        });
        if let Some(c) = c {
            c.notifications = s.notifications;
        }
    });
    disconnect
}

/// A label with a note and a switch at the right. True when it changed.
fn switch(ui: &mut Ui, t: &Theme, on: &mut bool, label: &str, note: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    parts::text(
        ui.painter(),
        pos2(r.min.x, r.min.y + 11.0),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        13.5,
        t.text,
    );
    parts::text(
        ui.painter(),
        pos2(r.min.x, r.min.y + 30.0),
        Align2::LEFT_CENTER,
        note,
        W::Regular,
        12.0,
        t.muted,
    );
    if resp.clicked() {
        *on = !*on;
    }
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), *on);
    let track = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(34.0, 20.0));
    ui.painter()
        .rect_filled(track, CornerRadius::same(10), t.hl_high.lerp_to_gamma(t.iris, k));
    ui.painter()
        .circle_filled(pos2(track.min.x + 10.0 + 14.0 * k, track.center().y), 7.0, t.on_accent(t.iris));
    resp.clicked()
}

pub fn theme_menu(ui: &Ui, t: &Theme, anchor: Rect, s: &mut Settings, actions: &mut Vec<Action>) {
    let ctx = ui.ctx();
    let choices: Vec<(Choice, &str)> = std::iter::once((Choice::System, "System"))
        .chain(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())))
        .collect();
    let h = choices.len() as f32 * 30.0 + 12.0;
    let area = egui::Area::new(Id::unique("theme-menu"))
        .order(Order::Foreground)
        .fixed_pos(pos2(anchor.min.x, anchor.min.y - h - 8.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(6).show(ui, |ui| {
                ui.set_width(200.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (c, label) in choices {
                    let (r, resp) = ui.allocate_exact_size(vec2(200.0, 30.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), t.hl_med);
                    }
                    let on = s.theme == c;
                    if on {
                        parts::icon(ui.painter(), pos2(r.min.x + 14.0, r.center().y), parts::Icon::Check, 13.0, t.iris);
                    }
                    let ink = if on { t.text } else { t.subtle };
                    parts::text(
                        ui.painter(),
                        pos2(r.min.x + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        W::Medium,
                        13.0,
                        ink,
                    );
                    if resp.clicked() {
                        s.theme = c;
                        s.save();
                        actions.push(Action::Close);
                    }
                }
            });
        });
    let outside = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
    });
    if outside {
        actions.push(Action::Close);
    }
}

pub fn shortcuts(ui: &Ui, t: &Theme, actions: &mut Vec<Action>) {
    let m = mod_key();
    let groups: [(&str, Vec<(String, &str)>); 3] = [
        (
            "Go to",
            vec![
                (format!("{m} K"), "Channel or person"),
                (format!("{m} N"), "New direct message"),
                (format!("{m} Shift A"), "Activity"),
                ("Alt Up / Down".into(), "Previous, next channel"),
                ("Alt Shift Up / Down".into(), "Previous, next unread"),
                ("Esc".into(), "Back, close the thread"),
                (format!("{m} ,"), "Settings"),
            ],
        ),
        (
            "Messages",
            vec![
                ("Up".into(), "Pick a message, in an empty field"),
                ("Enter or T".into(), "Open its thread"),
                ("R".into(), "React"),
                ("E".into(), "Edit"),
                ("C".into(), "Copy the text"),
                ("O".into(), "Open its picture, file or link"),
                ("Del".into(), "Delete"),
                ("Page Up / Down".into(), "Scroll"),
            ],
        ),
        (
            "Writing",
            vec![
                ("Shift Enter".into(), "New line"),
                (format!("{m} B, {m} I"), "Bold, italic"),
                (format!("{m} Shift X"), "Strikethrough"),
                (format!("{m} E, {m} Alt C"), "Code, code block"),
                (format!("{m} K"), "Link on the selected text"),
                (format!("{m} Shift 8 / 7"), "List, numbered list"),
                (format!("{m} Shift B"), "Quote"),
                (format!("{m} U"), "Attach files"),
            ],
        ),
    ];
    dialog(ui, t, "shortcuts", 460.0, actions, |ui, _| {
        line(ui, "Keyboard shortcuts", W::SemiBold, 20.0, t.text);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (name, keys) in groups {
                ui.add_space(12.0);
                line(ui, name, W::SemiBold, 12.0, t.subtle);
                ui.add_space(4.0);
                for (k, what) in keys {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
                    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, what, W::Regular, 13.0, t.text);
                    kbd(ui, t, r.right_center(), &k);
                }
            }
        });
    });
}

#[derive(Default)]
pub struct NewRoom {
    name: String,
    topic: String,
}

pub fn new_room(ui: &Ui, t: &Theme, s: &mut NewRoom, actions: &mut Vec<Action>) {
    let mut create = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    dialog(ui, t, "new-room", 400.0, actions, |ui, _| {
        line(ui, "New channel", W::SemiBold, 20.0, t.text);
        line(ui, "Everyone in the workspace can find it and join.", W::Regular, 13.0, t.subtle);
        ui.add_space(8.0);
        line(ui, "Name", W::SemiBold, 11.5, t.muted);
        let id = Id::unique("room-name");
        field(ui, t, id, &mut s.name, "website-launch", false);
        if ui.memory(|m| m.focused().is_none()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.add_space(4.0);
        line(ui, "Topic", W::SemiBold, 11.5, t.muted);
        field(ui, t, Id::unique("room-topic"), &mut s.topic, "Optional", false);
        ui.add_space(10.0);
        create |= primary_button(ui, t, "Create channel", ui.available_width()).clicked();
    });
    if create && !s.name.trim().is_empty() {
        actions.push(Action::Close);
        actions.push(Action::Create(s.name.trim().to_string(), s.topic.trim().to_string()));
    }
}

pub fn delete(ui: &Ui, t: &Theme, id: &str, preview: &str, actions: &mut Vec<Action>) {
    let mut yes = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    dialog(ui, t, "delete", 400.0, actions, |ui, actions| {
        line(ui, "Delete this message?", W::SemiBold, 17.0, t.text);
        ui.add_space(2.0);
        line(ui, preview, W::Regular, 13.0, t.subtle);
        line(ui, "It goes away for everyone and cannot come back.", W::Regular, 13.0, t.subtle);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            yes |= parts::button(ui, t, "Delete", parts::Btn::Danger, None).clicked();
            ui.add_space(6.0);
            if parts::button(ui, t, "Cancel", parts::Btn::Ghost, None).clicked() {
                actions.push(Action::Close);
            }
        });
    });
    if yes {
        actions.push(Action::Close);
        actions.push(Action::DeleteNow(id.to_string()));
    }
}
