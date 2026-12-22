use eframe::egui::{Align, Align2, CursorIcon, Layout, Sense, Ui, pos2, vec2};

use crate::app::{App, count, tally};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = match &app.snap {
        Some(s) => {
            let (_, bad, all) = tally(s);
            let mut sub = count(all, "server");
            if bad > 0 {
                sub.push_str(&format!(" · {bad} with problems"));
            }
            sub
        }
        None => "Looking for servers".into(),
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        layout::title(ui, t, "Dev servers", &sub, 205.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Ask every page again (R)").clicked() {
                app.refresh();
            }
            ui.add_space(8.0);
            all_ports(ui, t, app);
        });
    });
}

fn all_ports(ui: &mut Ui, t: &Theme, app: &mut App) {
    let on = app.settings.all;
    let tip = "Also show databases, system services and desktop apps (A)";
    let p = ui.painter().clone();
    let label = "All ports";
    let ts = parts::text_size(&p, label, W::SemiBold, 12.0);
    let sw = parts::switch(ui, t, on, true).on_hover_text(tip);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x, 24.0), Sense::click());
    let c = if on { t.text } else { t.subtle };
    parts::text(&p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, c);
    if sw.clicked() || resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.set_all(!on);
    }
}
