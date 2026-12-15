pub mod canvas;
pub mod details;
pub mod export;
pub mod grid;
pub mod strip;
pub mod topbar;

use eframe::egui::{Rect, Ui, pos2};

use crate::app::App;
use crate::theme::Theme;

pub const TOP: f32 = 56.0;
pub const STRIP: f32 = 100.0;
pub const DETAILS: f32 = 300.0;

/// Top bar, image, details on the right and the filmstrip below. Fullscreen shows the image only.
/// The grid takes the place of the image, the details and the filmstrip.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    if app.fullscreen {
        canvas::show(ui, t, app, full);
        return;
    }
    let strip_h = if app.settings.strip && app.folder.images.len() > 1 {
        STRIP
    } else {
        0.0
    };
    // Narrow windows keep the image and drop the panel.
    let details_w = if app.settings.details && app.current().is_some() && full.width() > 720.0 {
        DETAILS
    } else {
        0.0
    };
    let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP));
    if app.grid {
        app.frame = None;
        topbar::show(ui, t, app, top);
        grid::show(ui, t, app, Rect::from_min_max(pos2(full.min.x, top.max.y), full.max));
        return;
    }
    let body_bottom = full.max.y - strip_h;
    let canvas = Rect::from_min_max(
        pos2(full.min.x, top.max.y),
        pos2(full.max.x - details_w, body_bottom),
    );
    topbar::show(ui, t, app, top);
    canvas::show(ui, t, app, canvas);
    if details_w > 0.0 {
        let r = Rect::from_min_max(pos2(canvas.max.x, top.max.y), pos2(full.max.x, body_bottom));
        details::show(ui, t, app, r);
    }
    if strip_h > 0.0 {
        let r = Rect::from_min_max(pos2(full.min.x, body_bottom), full.max);
        strip::show(ui, t, app, r);
    }
}
