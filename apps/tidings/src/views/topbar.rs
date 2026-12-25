use eframe::egui::{Align, Align2, CursorIcon, Layout, Sense, Ui, pos2, vec2};

use crate::actions::Action;
use crate::app::{App, count};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = match &app.snap {
        Some(s) => {
            let mut sub = vec![count(s.notes.len(), "notification")];
            let apps = s.apps().iter().filter(|a| a.count > 0).count();
            if apps > 0 {
                sub.push(count(apps, "app"));
            }
            if !s.daemon.running {
                let who = if s.daemon.other.is_empty() {
                    "daemon not running".into()
                } else {
                    format!("{} shows popups", s.daemon.other)
                };
                sub.push(who);
            }
            sub.join(" · ")
        }
        None => "Reading notifications".into(),
    };
    let daemon = app.daemon_runs();
    let waiting = app.snap.as_ref().map_or(0, |s| s.daemon.waiting);
    let narrow = ui.available_width() < 700.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        layout::title(ui, t, "Notifications", &sub, if narrow { 80.0 } else { 440.0 });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Read again (R)").clicked() {
                app.refresh();
            }
            if !narrow {
                clear(ui, t, app);
                ui.add_space(8.0);
                dnd(ui, t, app, daemon, waiting);
            }
        });
    });
    if narrow {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            dnd(ui, t, app, daemon, waiting);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| clear(ui, t, app));
        });
    }
}

fn clear(ui: &mut Ui, t: &Theme, app: &mut App) {
    let has_notes = app.snap.as_ref().is_some_and(|s| !s.notes.is_empty());
    let armed = app.clear_is_armed();
    let (label, kind) = if armed { ("Click again to clear", Btn::Primary) } else { ("Clear all", Btn::Ghost) };
    let clear = ui.add_enabled_ui(has_notes, |ui| parts::button(ui, t, label, kind, Some(Icon::Trash), None)).inner;
    if clear.on_hover_text("Delete every notification from the history").clicked() {
        app.clear_all(ui.ctx());
    }
}

/// The do not disturb switch, its label and how many popups wait.
fn dnd(ui: &mut Ui, t: &Theme, app: &mut App, daemon: bool, waiting: u32) {
    let on = app.paused();
    let sw = parts::switch(ui, t, on, daemon && app.busy == 0);
    let sw = sw.on_hover_text(
        "Popups wait until you turn it off (D). Critical ones still show, and the history keeps all of them.",
    );
    if sw.clicked() {
        app.act(ui.ctx(), Action::SetPaused(!on));
    }
    let p = ui.painter().clone();
    let label = "Do not disturb";
    let ts = parts::text_size(&p, label, W::SemiBold, 12.0);
    let note = (on && waiting > 0).then(|| format!("{waiting} waiting"));
    let ns = note.as_ref().map_or(0.0, |n| parts::text_size(&p, n, W::Medium, 11.0).x + 8.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + ns + 22.0, 24.0), Sense::click());
    if daemon && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.act(ui.ctx(), Action::SetPaused(!on));
    }
    let ic = if on { Icon::Moon } else { Icon::Bell };
    parts::icon(&p, pos2(r.min.x + 8.0, r.center().y), ic, 14.0, if on { t.iris } else { t.subtle });
    let l = parts::text(
        &p,
        pos2(r.min.x + 22.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        12.0,
        if on { t.text } else { t.subtle },
    );
    if let Some(n) = note {
        parts::text(&p, pos2(l.max.x + 8.0, r.center().y + 0.5), Align2::LEFT_CENTER, &n, W::Medium, 11.0, t.gold);
    }
}
