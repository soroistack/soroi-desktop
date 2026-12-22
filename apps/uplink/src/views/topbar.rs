use eframe::egui::{Align, Align2, Layout, Sense, Ui, pos2, vec2};

use crate::actions::Action;
use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (host, sub, wifi, wifi_hw, scanning) = match &app.snap {
        Some(s) => {
            let saved = s.profiles.len();
            let mut sub = vec![format!("{saved} saved connection{}", if saved == 1 { "" } else { "s" })];
            if let Some(d) = s.primary() {
                sub.insert(0, d.name.clone());
            }
            (s.hostname.clone(), sub.join(" · "), s.general.wifi, s.general.wifi_hw, s.scanning)
        }
        None => ("Uplink".into(), (if cfg!(target_os = "macos") { "Reading the network" } else { "Reading NetworkManager" }).into(), false, true, false),
    };
    let has_wifi = app.snap.as_ref().is_some_and(|s| s.wifi_device().is_some());
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        layout::title(ui, t, &host, &sub, if has_wifi { 260.0 } else { 130.0 });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if has_wifi {
                let r = parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Scan for networks (R)");
                if r.clicked() {
                    app.rescan();
                }
                ui.add_space(6.0);
                let tip = if wifi_hw { "Turn Wi-Fi on or off" } else { "A hardware switch or the airplane mode key blocks Wi-Fi" };
                let sw = parts::switch(ui, t, wifi && wifi_hw, wifi_hw).on_hover_text(tip);
                if sw.clicked() {
                    app.act(ui.ctx(), Action::WifiRadio(!wifi));
                }
                ui.label(eframe::egui::RichText::new("Wi-Fi").font(crate::theme::font(W::SemiBold, 12.0)).color(t.subtle));
                ui.add_space(14.0);
            }
            status(ui, t, scanning, !app.busy.is_empty());
        });
    });
}

fn status(ui: &mut Ui, t: &Theme, scanning: bool, busy: bool) {
    let label = if busy {
        "Working"
    } else if scanning {
        "Scanning"
    } else {
        "Live"
    };
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ts.x + 18.0, 20.0), Sense::hover());
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.muted);
    let dot = pos2(r.min.x - 11.5, r.center().y);
    if scanning || busy {
        parts::spinner(&p, dot, 5.0, t.iris, ui.input(|i| i.time));
    } else {
        p.circle_filled(dot, 3.5, t.foam);
    }
}
