use eframe::egui::{self, Align2, CursorIcon, Ui, pos2};

use super::modal;
use crate::app::App;
use crate::model::Look;
use crate::theme::parts;
use crate::theme::{Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(f) = &app.looks_form else { return };
    let mut clicked = None;
    modal::show(ctx, t, "looks", 560.0, |ui| {
        modal::heading(ui, t, "Open", "");
        ui.spacing_mut().item_spacing.y = 4.0;
        let widths = f.looks.iter().map(|l| parts::text_size(ui.painter(), &l.name, W::SemiBold, 13.5).x);
        let names = widths.fold(60.0, f32::max);
        for (i, look) in f.looks.iter().enumerate() {
            if row(ui, t, look, names, i, i == f.row) {
                clicked = Some(i);
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0);
        let digits = format!("1-{}", f.looks.len().min(9));
        modal::hints(ui, t, &[(&digits, "Open"), ("\u{2191}\u{2193} Enter", "Choose"), ("Esc", "Close")]);
    });
    if let Some(i) = clicked {
        app.pick_look(i);
    }
}

fn row(ui: &mut Ui, t: &Theme, look: &Look, names: f32, i: usize, on: bool) -> bool {
    let (r, resp) = modal::frame(ui, t, 40.0, on);
    let p = ui.painter().with_clip_rect(r);
    let y = r.center().y;
    if i < 9 {
        parts::kbd(&p, t, pos2(r.min.x + 12.0, y), &(i + 1).to_string());
    }
    parts::text(&p, pos2(r.min.x + 40.0, y), Align2::LEFT_CENTER, &look.name, W::SemiBold, 13.5, t.text);
    let left = r.min.x + 40.0 + names + 24.0;
    let detail = parts::cut(&p, &look.detail, W::Mono, 12.0, t.subtle, r.max.x - 14.0 - left);
    p.galley(pos2(left, y - detail.size().y / 2.0), detail, t.subtle);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
