use eframe::egui::{Align, Layout, Sense, Ui, vec2};

use crate::app::App;
use crate::format::count;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = match &app.snap {
        Some(s) => {
            let mut sub = count(s.hosts.len(), "host");
            let up = s.hosts.iter().filter(|h| h.is_up()).count();
            if up > 0 {
                sub.push_str(&format!(" \u{00b7} {up} answer"));
            }
            if s.discovering {
                sub.push_str(" \u{00b7} looking on the network");
            }
            sub
        }
        None => "Reading ~/.ssh/config".into(),
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        layout::title(ui, t, "SSH hosts", &sub, 210.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            let tip = "Read the config again and check every host (R)";
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text(tip).clicked() {
                app.refresh();
            }
            let add = parts::button(ui, t, "Add host", Btn::Secondary, Some(Icon::Plus), Some("N"));
            if add.on_hover_text("Adds a Host block to ~/.ssh/config").clicked() {
                app.open_add();
            }
        });
    });
}
