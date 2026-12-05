use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Tab};
use crate::days;
use crate::model::{Entry, Group};
use crate::money::format_money;
use crate::theme::parts::{self, Btn, Icon, key_hint};
use crate::theme::{Theme, W, font};
use crate::views::{field, net_color, wrapped};

const PAD: f32 = 28.0;

pub fn empty(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let area = Rect::from_min_size(pos2(r.min.x + PAD, r.min.y + PAD + 8.0), vec2((r.width() - 2.0 * PAD).min(420.0), 200.0));
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        wrapped(ui, t, "No group yet", W::SemiBold, 20.0, t.text);
        let text = if matches!(app.sync_status, crate::app::SyncStatus::Syncing) && app.state.cursor.is_none() {
            "Getting your groups from Soroi Split…"
        } else {
            "Make a group for a trip, a flat or a dinner. Everyone in your workspace sees it."
        };
        wrapped(ui, t, text, W::Regular, 13.5, t.subtle);
        if app.account.is_some() && parts::button(ui, t, "New group", Btn::Primary, Some(Icon::Plus), None).clicked() {
            app.open_new_group();
            app.load_members(ui.ctx());
        }
    });
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    let Some(g) = app.group().cloned() else { return };
    let r = ui.max_rect();
    let ctx = ui.ctx().clone();
    let inner = Rect::from_min_max(pos2(r.min.x + PAD, r.min.y + 22.0), pos2(r.max.x - PAD, r.max.y));
    let w = inner.width();

    // Header: name and totals on the left, actions on the right.
    let head = Rect::from_min_size(inner.min, vec2(w, 46.0));
    let p = ui.painter().clone();
    // Narrow windows drop the key hints, so the title keeps its room.
    let roomy = w >= 760.0;
    let actions_w = if roomy { 400.0 } else { 280.0 };
    let mut name = g.name.clone();
    while parts::text_size(&p, &name, W::SemiBold, 21.0).x > w - actions_w - 16.0 && name.chars().count() > 4 {
        name = format!("{}…", name.chars().take(name.chars().count().saturating_sub(3)).collect::<String>().trim_end());
    }
    parts::text(&p, head.min + vec2(0.0, 12.0), Align2::LEFT_CENTER, &name, W::SemiBold, 21.0, t.text);
    let people = if g.people.len() == 1 { "1 person".to_string() } else { format!("{} people", g.people.len()) };
    let sub = format!("{people} · {} spent", format_money(g.spent(), &g.currency));
    parts::text(&p, head.min + vec2(0.0, 37.0), Align2::LEFT_CENTER, &sub, W::Medium, 12.5, t.muted);
    let actions = Rect::from_min_max(pos2(head.max.x - actions_w, head.min.y), pos2(head.max.x, head.min.y + 30.0));
    ui.scope_builder(UiBuilder::new().max_rect(actions).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let gear = ui.add_enabled_ui(app.account.is_some(), |ui| parts::icon_button(ui, t, Icon::Gear, false)).inner;
        if gear.on_hover_text("Group name and people").clicked() {
            app.open_group_settings();
            app.load_members(&ctx);
        }
        if parts::icon_button(ui, t, Icon::Export, false).on_hover_text(format!("Download as CSV  {}", key_hint("Ctrl+E"))).clicked() {
            app.export_csv(&ctx);
        }
        if parts::button(ui, t, "Payment", Btn::Secondary, None, roomy.then(|| key_hint("Ctrl+P")).as_deref()).clicked() {
            app.open_payment(None);
        }
        if parts::button(ui, t, "Expense", Btn::Primary, Some(Icon::Plus), roomy.then(|| key_hint("Ctrl+N")).as_deref()).clicked() {
            app.open_expense();
        }
    });

    // Quick add.
    let quick = Rect::from_min_size(pos2(inner.min.x, head.max.y + 18.0), vec2(w, 40.0));
    ui.scope_builder(UiBuilder::new().max_rect(quick), |ui| quick_add(ui, t, app, &g, w));
    let mut y = quick.max.y + 6.0;
    if let Some(e) = &app.quick.error {
        parts::text(&p, pos2(inner.min.x + 4.0, y + 8.0), Align2::LEFT_CENTER, e, W::Medium, 12.0, t.readable(t.love, t.base));
        y += 18.0;
    }

    // Tabs.
    let tabs = Rect::from_min_size(pos2(inner.min.x, y + 12.0), vec2(w, 30.0));
    let mut tab_list = vec![(Tab::Expenses, "Expenses"), (Tab::Activity, "Activity")];
    if narrow {
        tab_list.push((Tab::Expenses, "Balances"));
    }
    let balances_tab = Id::unique("balances-tab");
    let mut on_balances = narrow && ui.memory(|m| m.data.get_temp::<bool>(balances_tab)).unwrap_or(false);
    let mut x = tabs.min.x;
    for (i, (tab, label)) in tab_list.iter().enumerate() {
        let is_bal = i == 2;
        let on = if is_bal { on_balances } else { !on_balances && app.tab == *tab };
        let size = parts::text_size(&p, label, W::SemiBold, 13.0);
        let rect = Rect::from_min_size(pos2(x, tabs.min.y), vec2(size.x + 22.0, 30.0));
        let resp = ui.interact(rect, Id::unique(("tab", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let fill = if on { t.hl_med } else if resp.hovered() { t.hl_low } else { t.base };
        p.rect_filled(rect, CornerRadius::same(7), fill);
        parts::text(&p, rect.center(), Align2::CENTER_CENTER, label, W::SemiBold, 13.0, if on { t.text } else { t.subtle });
        if resp.clicked() {
            on_balances = is_bal;
            if !is_bal {
                app.tab = *tab;
            }
        }
        x = rect.max.x + 4.0;
    }
    if narrow {
        ui.memory_mut(|m| m.data.insert_temp(balances_tab, on_balances));
    }

    let list = Rect::from_min_max(pos2(r.min.x, tabs.max.y + 10.0), r.max);
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        if on_balances {
            crate::views::balances::show(ui, t, app);
        } else if app.tab == Tab::Activity {
            activity(ui, t, &g);
        } else {
            entries(ui, t, app, &g);
        }
    });
}

fn combo_text(t: &Theme, s: &str) -> egui::RichText {
    egui::RichText::new(s).font(font(W::Medium, 13.0)).color(t.text)
}

fn quick_add(ui: &mut Ui, t: &Theme, app: &mut App, g: &Group, w: f32) {
    let r = ui.max_rect();
    ui.painter().rect_filled(r, CornerRadius::same(9), t.surface);
    let you = g.you().map(|p| p.id.clone());
    let payer = app.quick.payer.clone().or(you.clone()).or(g.people.first().map(|p| p.id.clone())).unwrap_or_default();
    let mut submit = false;
    let row = r.shrink2(vec2(6.0, 4.0));
    ui.scope_builder(UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        // Drop-downs sit on a fill, like the text fields, with no outline.
        let v = ui.visuals_mut();
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.bg_stroke = egui::Stroke::NONE;
        }
        v.widgets.inactive.weak_bg_fill = t.base;
        v.widgets.hovered.weak_bg_fill = t.hl_low;
        v.widgets.open.weak_bg_fill = t.hl_low;
        let roomy = w >= 760.0;
        let (amount_w, payer_w, split_w) = if roomy { (130.0, 140.0, 170.0) } else { (96.0, 104.0, 120.0) };
        let title_w = (w - amount_w - payer_w - split_w - 12.0 - 4.0 * 6.0 - if roomy { 84.0 } else { 52.0 }).max(110.0);
        let title = field(ui, t, "quick-title", &mut app.quick.title, "What was it for?", title_w, false);
        if app.quick.focus {
            title.request_focus();
            app.quick.focus = false;
        }
        let amount = field(ui, t, "quick-amount", &mut app.quick.amount, &format!("0.00 {}", g.currency), amount_w, true);
        let enter = |r: &egui::Response| r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
        submit |= enter(&title) || enter(&amount);
        if title.changed() || amount.changed() {
            app.quick.error = None;
        }
        let payer_name = if Some(&payer) == you.as_ref() { "You paid".to_string() } else { format!("{} paid", g.name_of(&payer)) };
        egui::ComboBox::from_id_salt("quick-payer").selected_text(combo_text(t, &payer_name)).width(payer_w).show_ui(ui, |ui| {
            for p in &g.people {
                let label = if p.is_you { "You paid".to_string() } else { format!("{} paid", p.name) };
                if ui.selectable_label(p.id == payer, combo_text(t, &label)).clicked() {
                    app.quick.payer = Some(p.id.clone());
                }
            }
        });
        let split_name = match &app.quick.only {
            None => "Split equally".to_string(),
            Some(id) if Some(id) == you.as_ref() => "All for you".to_string(),
            Some(id) => format!("All for {}", g.name_of(id)),
        };
        egui::ComboBox::from_id_salt("quick-split").selected_text(combo_text(t, &split_name)).width(split_w).show_ui(ui, |ui| {
            if ui.selectable_label(app.quick.only.is_none(), combo_text(t, "Split equally with everyone")).clicked() {
                app.quick.only = None;
            }
            for p in &g.people {
                let label = if p.is_you { "All for you".to_string() } else { format!("All for {}", p.name) };
                if ui.selectable_label(app.quick.only.as_deref() == Some(p.id.as_str()), combo_text(t, &label)).clicked() {
                    app.quick.only = Some(p.id.clone());
                }
            }
            ui.separator();
            if ui.selectable_label(false, combo_text(t, "Other split…")).clicked() {
                app.open_expense();
            }
        });
        submit |= parts::button(ui, t, "Add", Btn::Primary, None, roomy.then_some("Enter")).clicked();
    });
    if submit {
        app.add_quick();
    }
}

/// What the entry did to your balance, for the right side of a row.
fn your_part(t: &Theme, g: &Group, e: &Entry, bg: egui::Color32) -> (String, egui::Color32) {
    let Some(me) = g.you() else { return (String::new(), t.muted) };
    let Some(s) = e.shares.iter().find(|s| s.person_id == me.id) else { return ("not involved".into(), t.muted) };
    let net = s.paid - s.owed;
    let word = if e.kind == "payment" {
        if net > 0 { "you paid" } else { "you got" }
    } else if net > 0 {
        "you lent"
    } else if net < 0 {
        "you borrowed"
    } else {
        "you are even"
    };
    let shown = if e.kind == "payment" { e.amount } else { net.abs() };
    // A payment evens balances out; it is neither good nor bad news.
    let color = if net == 0 || e.kind == "payment" { t.subtle } else { net_color(t, net, bg) };
    (format!("{word} {}", format_money(shown, &g.currency)), color)
}

fn who_paid(g: &Group, e: &Entry) -> String {
    let payers: Vec<_> = e.shares.iter().filter(|s| s.paid > 0).collect();
    if e.kind == "payment" {
        let to = e.shares.iter().find(|s| s.owed > 0).map(|s| g.name_in(&s.person_id)).unwrap_or_default();
        let from = payers.first().map(|s| g.name_of(&s.person_id)).unwrap_or_default();
        return format!("{from} paid {to}");
    }
    match payers.as_slice() {
        [one] => format!("{} paid {}", g.name_of(&one.person_id), format_money(e.amount, &g.currency)),
        _ => format!("{} people paid {}", payers.len(), format_money(e.amount, &g.currency)),
    }
}

fn entries(ui: &mut Ui, t: &Theme, app: &mut App, g: &Group) {
    let waiting: Vec<String> = app.state.queue.iter().filter(|o| o.group_id() == g.id).map(|o| o.entry_id().to_string()).collect();
    let mut open = None;
    let mut delete = None;
    ScrollArea::vertical().id_salt("entries").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let w = ui.available_width();
        if g.entries.is_empty() {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.vertical(|ui| wrapped(ui, t, "No expenses yet. Type one above and press Enter.", W::Regular, 13.5, t.muted));
            });
        }
        let mut day = String::new();
        for e in &g.entries {
            if e.day != day {
                day = e.day.clone();
                let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                parts::text(ui.painter(), pos2(r.min.x + PAD, r.max.y - 9.0), Align2::LEFT_CENTER, &days::label(&e.day), W::SemiBold, 11.5, t.muted);
            }
            let (row, resp) = ui.allocate_exact_size(vec2(w, 50.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let card = Rect::from_min_max(pos2(row.min.x + PAD - 10.0, row.min.y), pos2(row.max.x - PAD + 10.0, row.max.y));
            let fill = if resp.hovered() { t.hl_low } else { t.base };
            let p = ui.painter();
            p.rect_filled(card, CornerRadius::same(8), fill);
            let x = card.min.x + 12.0;
            let badge = Rect::from_center_size(pos2(x + 15.0, card.center().y), vec2(30.0, 30.0));
            let (ic, c) = if e.kind == "payment" { (Icon::Arrow, t.foam) } else { (Icon::Receipt, t.iris) };
            p.rect_filled(badge, CornerRadius::same(8), Theme::tint(c, 0.16));
            parts::icon(p, badge.center(), ic, 15.0, t.readable(c, fill));
            let tx = badge.max.x + 12.0;
            let (part, color) = your_part(t, g, e, fill);
            let part_w = parts::text_size(p, &part, W::SemiBold, 13.0).x;
            let room = card.max.x - tx - part_w - 60.0;
            let mut title = e.title.clone();
            while parts::text_size(p, &title, W::SemiBold, 13.5).x > room && title.chars().count() > 4 {
                title = format!("{}…", title.chars().take(title.chars().count().saturating_sub(3)).collect::<String>().trim_end());
            }
            parts::text(p, pos2(tx, card.min.y + 17.0), Align2::LEFT_CENTER, &title, W::SemiBold, 13.5, t.text);
            let mut sub = who_paid(g, e);
            if waiting.contains(&e.id) && app.account.is_some() {
                sub.push_str(" · waits to sync");
            }
            parts::text(p, pos2(tx, card.min.y + 35.0), Align2::LEFT_CENTER, &sub, W::Regular, 12.0, t.muted);
            let right = if resp.hovered() { card.max.x - 44.0 } else { card.max.x - 14.0 };
            parts::text(p, pos2(right, card.center().y), Align2::RIGHT_CENTER, &part, W::SemiBold, 13.0, color);
            if resp.hovered() || ui.rect_contains_pointer(card) {
                let bin = Rect::from_center_size(pos2(card.max.x - 22.0, card.center().y), vec2(29.0, 29.0));
                let del = ui.scope_builder(UiBuilder::new().max_rect(bin), |ui| parts::icon_button(ui, t, Icon::Trash, false)).inner;
                if del.on_hover_text("Delete").clicked() {
                    delete = Some(e.id.clone());
                    continue;
                }
            }
            if resp.clicked() {
                open = Some(e.id.clone());
            }
        }
        ui.add_space(24.0);
    });
    if let Some(id) = delete {
        app.delete_entry(&g.id, &id);
    } else if let Some(id) = open {
        app.edit_entry(&id);
    }
}

fn activity(ui: &mut Ui, t: &Theme, g: &Group) {
    ScrollArea::vertical().id_salt("activity").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let w = ui.available_width();
        if g.activity.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.vertical(|ui| wrapped(ui, t, "Nothing here yet. Changes from everyone show up after the next sync.", W::Regular, 13.5, t.muted));
            });
        }
        for a in &g.activity {
            let who = if a.is_you { "You".to_string() } else { a.actor_name.clone() };
            let text = format!("{who} {}", a.text);
            let text_w = w - 2.0 * PAD - 90.0;
            let galley = ui.fonts_mut(|f| f.layout(text.clone(), font(W::Medium, 13.0), t.text, text_w));
            let lines: Vec<_> = a.changes.iter().map(|c| ui.fonts_mut(|f| f.layout(c.clone(), font(W::Mono, 11.5), t.subtle, text_w))).collect();
            let h = 16.0 + galley.size().y + lines.iter().map(|l| l.size().y + 2.0).sum::<f32>() + if a.via.is_some() { 18.0 } else { 0.0 };
            let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            let x = row.min.x + PAD;
            let dot = if a.is_you { t.iris } else { t.foam };
            p.circle_filled(pos2(x + 3.0, row.min.y + 8.0 + galley.size().y / 2.0), 3.0, dot);
            p.galley(pos2(x + 16.0, row.min.y + 8.0), galley.clone(), t.text);
            let mut y = row.min.y + 8.0 + galley.size().y + 2.0;
            for l in lines {
                p.galley(pos2(x + 16.0, y), l.clone(), t.subtle);
                y += l.size().y + 2.0;
            }
            if let Some(via) = &a.via {
                parts::text(p, pos2(x + 16.0, y + 7.0), Align2::LEFT_CENTER, &format!("via {via}"), W::Medium, 11.0, t.muted);
            }
            parts::text(p, pos2(row.max.x - PAD, row.min.y + 8.0 + 8.0), Align2::RIGHT_CENTER, &days::when(&a.created_at), W::Medium, 11.5, t.muted);
        }
        ui.add_space(24.0);
    });
}
