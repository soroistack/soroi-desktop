pub mod empty;
pub mod overlay;
pub mod panel;
pub mod screen;

use eframe::egui::{Margin, Ui};

use crate::app::App;
use crate::theme::{Theme, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    eframe::egui::Frame::NONE.inner_margin(Margin::ZERO).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        let area = ui.max_rect();
        // Sets up mpv's renderer on the first frame. The pixel it draws is painted over.
        if !app.video.ready()
            && let Some(p) = &app.player
        {
            let mpv = p.mpv.clone();
            app.video.paint(ui, eframe::egui::Rect::from_min_size(area.min, eframe::egui::vec2(1.0, 1.0)), &mpv);
            ui.ctx().request_repaint();
        }
        if app.loaded.is_none() {
            empty::show(ui, t, app, area);
            return;
        }
        let k = motion::toggle(ui.ctx(), eframe::egui::Id::unique("panel-open"), app.panel.is_some());
        let video_area = area;
        let controls = if k > 0.0 {
            eframe::egui::Rect::from_min_max(area.min, eframe::egui::pos2(area.max.x - panel::WIDTH * k, area.max.y))
        } else {
            area
        };
        screen::show(ui, t, app, video_area, controls);
        if k > 0.0 {
            panel::show(ui, t, app, area, k);
        }
    });
}
