use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::money::{CURRENCIES, format_money};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::views::{caption, dialog, field, net_color, wrapped};

const ROW_H: f32 = 54.0;

/// The left column: every group with your balance in it.
pub fn sidebar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    parts::text(&p, pos2(r.min.x + 20.0, r.min.y + 26.0), Align2::LEFT_CENTER, "Groups", W::SemiBold, 12.0, t.subtle);
    let plus = Rect::from_center_size(pos2(r.max.x - 26.0, r.min.y + 26.0), vec2(29.0, 29.0));
    let add = ui.scope_builder(UiBuilder::new().max_rect(plus), |ui| {
        ui.add_enabled_ui(!app.demo, |ui| parts::icon_button(ui, t, Icon::Plus, false)).inner
    });
    if add.inner.on_hover_text("New group").clicked() {
        app.open_new_group();
        app.load_members(ui.ctx());
    }
    let list = Rect::from_min_max(pos2(r.min.x + 8.0, r.min.y + 48.0), pos2(r.max.x - 8.0, r.max.y - 8.0));
    let mut pick = None;
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        ScrollArea::vertical().id_salt("groups").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if app.groups.is_empty() {
                ui.add_space(8.0);
                wrapped(ui, t, if app.account.is_some() { "No groups yet. Make one with +." } else { "No groups." }, W::Regular, 13.0, t.muted);
            }
            for g in &app.groups {
                let on = app.selected.as_deref() == Some(g.id.as_str());
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let p = ui.painter();
                let fill = if on { t.hl_med } else if resp.hovered() { t.hl_low } else { t.surface };
                p.rect_filled(row, CornerRadius::same(8), fill);
                let x = row.min.x + 12.0;
                let name_w = row.width() - 24.0;
                let name = p.layout_no_wrap(g.name.clone(), crate::theme::font(W::SemiBold, 13.5), t.text);
                let clipped = if name.size().x > name_w { format!("{}…", g.name.chars().take(24).collect::<String>()) } else { g.name.clone() };
                parts::text(p, pos2(x, row.min.y + 18.0), Align2::LEFT_CENTER, &clipped, W::SemiBold, 13.5, t.text);
                let (line, color) = match g.my_net() {
                    Some(n) if n > 0 => (format!("You get back {}", format_money(n, &g.currency)), net_color(t, n, fill)),
                    Some(n) if n < 0 => (format!("You owe {}", format_money(-n, &g.currency)), net_color(t, n, fill)),
                    Some(_) => ("You are even".into(), t.muted),
                    None => (format!("{} people", g.people.len()), t.muted),
                };
                parts::text(p, pos2(x, row.min.y + 37.0), Align2::LEFT_CENTER, &line, W::Medium, 12.0, color);
                if resp.clicked() {
                    pick = Some(g.id.clone());
                }
            }
        });
    });
    if let Some(id) = pick {
        app.select(&id);
    }
}

/// New group: a name, a currency and the other people. You are in it already.
pub fn new_group(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let mut create = false;
    let mut cancel = false;
    let close = dialog(ctx, t, "new-group", 440.0, |ui, inner| {
        let Some(f) = &mut app.new_group else { return };
        let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "New group", W::SemiBold, 20.0, t.text);
        caption(ui, t, "Name");
        let name = field(ui, t, "ng-name", &mut f.name, "Trip to Tartu", inner, false);
        if !name.has_focus() && f.name.is_empty() && !ui.ctx().memory(|m| m.focused().is_some()) {
            name.request_focus();
        }
        caption(ui, t, "Currency");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for c in CURRENCIES {
                let on = f.currency == c;
                if chip(ui, t, c, on).clicked() {
                    f.currency = c.to_string();
                }
            }
        });
        caption(ui, t, "Other people");
        field(ui, t, "ng-people", &mut f.people, "Jaan, Liis, Toomas", inner, false);
        wrapped(ui, t, "Separate names with commas. A workspace member's name or e-mail links their account; others join as guests.", W::Regular, 12.0, t.muted);
        if let Some(e) = &f.error {
            wrapped(ui, t, e, W::Medium, 12.5, t.readable(t.love, t.surface));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            create = parts::button(ui, t, "Make group", Btn::Primary, None, Some("Enter")).clicked();
            cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked();
        });
        create |= ui.input(|i| i.key_pressed(egui::Key::Enter));
    });
    if create {
        app.create_group();
    }
    if close || cancel {
        app.new_group = None;
    }
}

fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool) -> egui::Response {
    let ts = parts::text_size(ui.painter(), label, W::MonoMedium, 11.5);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 16.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if on { Theme::tint(t.iris, 0.22) } else if resp.hovered() { t.hl_med } else { t.base };
    ui.painter().rect_filled(r, CornerRadius::same(6), fill);
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::MonoMedium, 11.5, if on { t.text } else { t.subtle });
    resp
}

/// Group settings: rename, people, delete.
pub fn settings(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(gid) = app.group_settings.as_ref().map(|f| f.group_id.clone()) else { return };
    let Some(g) = app.groups.iter().find(|g| g.id == gid).cloned() else {
        app.group_settings = None;
        return;
    };
    let members = app.members.clone();
    let mut rename = false;
    let mut add: Option<(String, Option<String>)> = None;
    let mut remove: Option<(String, String)> = None;
    let mut delete = false;
    let mut done = false;
    let close = dialog(ctx, t, "group-settings", 460.0, |ui, inner| {
        let Some(f) = &mut app.group_settings else { return };
        let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Group", W::SemiBold, 20.0, t.text);
        caption(ui, t, "Name");
        ui.horizontal(|ui| {
            let resp = field(ui, t, "gs-name", &mut f.name, "Name", inner - 90.0, false);
            rename |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            rename |= parts::button(ui, t, "Rename", Btn::Secondary, None, None).clicked();
        });
        caption(ui, t, &format!("People · {}", g.currency));
        let balances = g.balances();
        for p in &g.people {
            let net = balances.iter().find(|b| b.0 == p.id).map_or(0, |b| b.1);
            let (row, _) = ui.allocate_exact_size(vec2(inner, 32.0), Sense::hover());
            ui.painter().rect_filled(row, CornerRadius::same(7), t.base);
            let label = if p.is_you { format!("{} (you)", p.name) } else { p.name.clone() };
            parts::text(ui.painter(), row.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, &label, W::Medium, 13.0, t.text);
            let kind = if p.user_id.is_some() { "member" } else { "guest" };
            let kx = row.min.x + 12.0 + parts::text_size(ui.painter(), &label, W::Medium, 13.0).x + 8.0;
            parts::text(ui.painter(), pos2(kx, row.center().y), Align2::LEFT_CENTER, kind, W::Regular, 11.5, t.muted);
            let x = Rect::from_center_size(pos2(row.max.x - 18.0, row.center().y), vec2(29.0, 29.0));
            let can = net == 0 && !p.is_you;
            let resp = ui.scope_builder(UiBuilder::new().max_rect(x), |ui| ui.add_enabled_ui(can, |ui| parts::icon_button(ui, t, Icon::X, false)).inner).inner;
            let resp = resp.on_hover_text(if can { "Remove from the group" } else if p.is_you { "You stay in your groups" } else { "Settle up first: this person has a balance" });
            if resp.clicked() {
                remove = Some((p.id.clone(), p.name.clone()));
            }
        }
        ui.horizontal(|ui| {
            let resp = field(ui, t, "gs-person", &mut f.new_person, "Add a person by name", inner - 70.0, false);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if parts::button(ui, t, "Add", Btn::Secondary, Some(Icon::Plus), None).clicked() || enter {
                add = Some((f.new_person.clone(), None));
            }
        });
        let free: Vec<_> = members.iter().filter(|m| !g.people.iter().any(|p| p.user_id.as_deref() == Some(m.user_id.as_str()))).collect();
        if !free.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for m in free {
                    let name = if m.name.is_empty() { m.email.clone() } else { m.name.clone() };
                    if chip(ui, t, &format!("+ {name}"), false).on_hover_text(&m.email).clicked() {
                        add = Some((name, Some(m.user_id.clone())));
                    }
                }
            });
        }
        if let Some(e) = &f.error {
            wrapped(ui, t, e, W::Medium, 12.5, t.readable(t.love, t.surface));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            done = parts::button(ui, t, "Done", Btn::Primary, None, None).clicked();
            if f.confirm_delete {
                delete = parts::button(ui, t, "Delete for everyone", Btn::Secondary, Some(Icon::Trash), None).clicked();
                if parts::button(ui, t, "Keep it", Btn::Ghost, None, None).clicked() {
                    f.confirm_delete = false;
                }
            } else if parts::button(ui, t, "Delete group", Btn::Ghost, Some(Icon::Trash), None).clicked() {
                f.confirm_delete = true;
            }
        });
        if f.confirm_delete {
            wrapped(ui, t, "This deletes the group, its expenses and its log for everyone in the workspace.", W::Regular, 12.0, t.readable(t.love, t.surface));
        }
    });
    if rename {
        app.rename_group();
    } else if let Some((name, user)) = add {
        app.add_person(name, user);
    } else if let Some((id, name)) = remove {
        app.remove_person(id, name);
    } else if delete {
        app.delete_group();
    }
    if close || done {
        app.group_settings = None;
    }
}
