use eframe::egui::{Align, Align2, Layout, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::hw::Status;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (host, sub) = match &app.snap {
        Some(s) => {
            let n = s.devices.len();
            let missing = s.devices.iter().filter(|d| d.status == Status::NoDriver { expected: true }).count();
            let model = [crate::hw::ids::short_vendor(&s.machine.vendor), s.machine.model.clone()]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let mut sub = vec![format!("{n} devices")];
            if !model.is_empty() {
                sub.insert(0, model);
            }
            if missing > 0 {
                sub.push(format!("{missing} without a driver"));
            }
            if !s.machine.kernel.is_empty() {
                let os = if cfg!(target_os = "macos") { "macOS" } else { "Linux" };
                sub.push(format!("{os} {}", s.machine.kernel));
            }
            (s.machine.hostname.clone(), sub.join(" · "))
        }
        None => ("Manifest".into(), "Reading devices".into()),
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        let narrow = ui.available_width() < 640.0;
        layout::title(ui, t, &host, &sub, if narrow { 215.0 } else { 320.0 });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if parts::icon_button(ui, t, Icon::Refresh, false).on_hover_text("Scan again (R)").clicked() {
                app.refresh();
            }
            let add = if narrow {
                parts::icon_button(ui, t, Icon::Bluetooth, false)
            } else {
                parts::button(ui, t, "Add device", Btn::Secondary, Some(Icon::Bluetooth), None)
            };
            if add.on_hover_text("Pair a Bluetooth device").clicked() {
                app.open_pairing(ui.ctx());
            }
            ui.add_space(4.0);
            status(ui, t, !app.busy.is_empty());
        });
    });
}

fn status(ui: &mut Ui, t: &Theme, busy: bool) {
    let label = if busy { "Working" } else { "Live" };
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ts.x + 18.0, 20.0), Sense::hover());
    resp.on_hover_text("Plugged and unplugged devices show at once");
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.muted);
    let dot = pos2(r.min.x - 11.5, r.center().y);
    if busy {
        parts::spinner(&p, dot, 5.0, t.iris, ui.input(|i| i.time));
    } else {
        p.circle_filled(dot, 3.5, t.foam);
    }
}
