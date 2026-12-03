use eframe::egui::{Align, Align2, Layout, Sense, Ui, pos2, vec2};

use super::title;
use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = match &app.snap {
        None => if cfg!(target_os = "macos") { "Reading the screens" } else { "Reading Hyprland" }.to_string(),
        Some(s) if s.error.is_some() => if cfg!(target_os = "macos") { "Cannot read the screens" } else { "Cannot reach Hyprland" }.to_string(),
        Some(s) => {
            let on = s.monitors.iter().filter(|m| !m.disabled).count();
            let off = s.monitors.len() - on;
            let empty = s.ports.iter().filter(|p| !p.connected).count();
            let mut parts = vec![format!("{on} on")];
            if off > 0 {
                parts.push(format!("{off} off"));
            }
            if empty > 0 {
                parts.push(format!("{empty} empty port{}", if empty == 1 { "" } else { "s" }));
            }
            parts.join(" · ")
        }
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        title(ui, t, "Displays", &sub);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Palette, app.theme_menu).on_hover_text("Theme");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Read the screens again (R)").clicked() {
                app.refresh();
            }
            ui.add_space(6.0);
            status(ui, t, app.busy);
        });
    });
}

fn status(ui: &mut Ui, t: &Theme, busy: Option<&str>) {
    let label = busy.unwrap_or("Live");
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ts.x + 18.0, 20.0), Sense::hover());
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.muted);
    let dot = pos2(r.min.x - 11.5, r.center().y);
    if busy.is_some() {
        parts::spinner(&p, dot, 5.0, t.iris, ui.input(|i| i.time));
    } else {
        p.circle_filled(dot, 3.5, t.foam);
    }
}
