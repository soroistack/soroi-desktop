use eframe::egui::{Align, Align2, Layout, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::sys::hypr::Provider;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = match &app.snap {
        _ if cfg!(target_os = "macos") && !app.demo => "macOS settings, saved with defaults".into(),
        None => "Reading your settings".to_string(),
        Some(_) if app.demo => "Demo · changes stay in this window".to_string(),
        Some(s) => match s.provider {
            Provider::Missing => "Hyprland is not running · GTK, Qt and app settings still work".into(),
            Provider::Hyprlang => "hyprland.conf · Hyprland changes last until you log out".into(),
            Provider::Lua if s.wired => "Hyprland settings saved in tailor.lua".into(),
            Provider::Lua => "Hyprland settings go to tailor.lua on the first change".into(),
        },
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        let p = ui.painter().clone();
        let ns = parts::text_size(&p, "Settings", W::Bold, 20.0);
        let ss = parts::text_size(&p, &sub, W::Medium, 12.0);
        let (r, _) = ui.allocate_exact_size(vec2(ns.x + 10.0 + ss.x, 30.0), Sense::hover());
        let n = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "Settings", W::Bold, 20.0, t.text);
        parts::text(&p, pos2(n.max.x + 10.0, n.bottom() - 1.0), Align2::LEFT_BOTTOM, &sub, W::Medium, 12.0, t.muted);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Palette, app.theme_menu).on_hover_text("Tailor's colors");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Read everything again (F5)").clicked() {
                app.refresh();
            }
            ui.add_space(6.0);
            status(ui, t, app);
        });
    });
}

fn status(ui: &mut Ui, t: &Theme, app: &App) {
    let recent = app.saved_at.is_some_and(|at| at.elapsed().as_secs_f32() < 2.0);
    let label = if app.busy {
        if app.snap.is_none() { "Reading" } else { "Saving" }
    } else if recent {
        "Saved"
    } else {
        "Live"
    };
    if recent {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ts.x + 18.0, 20.0), Sense::hover());
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.muted);
    let dot = pos2(r.min.x - 11.5, r.center().y);
    if app.busy {
        parts::spinner(&p, dot, 5.0, t.iris, ui.input(|i| i.time));
    } else if recent {
        parts::icon(&p, dot, Icon::Check, 12.0, t.foam);
    } else {
        p.circle_filled(dot, 3.5, t.foam);
    }
}
