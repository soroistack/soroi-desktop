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
        for (i, look) in f.looks.iter().enumerate() {
            if row(ui, t, look, i, i == f.row) {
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

fn row(ui: &mut Ui, t: &Theme, look: &Look, i: usize, on: bool) -> bool {
    let (r, resp) = modal::frame(ui, t, 54.0, on);
    let p = ui.painter().with_clip_rect(r);
    let y = r.center().y;
    if i < 9 {
        parts::kbd(&p, t, pos2(r.min.x + 12.0, y), &(i + 1).to_string());
    }
    let left = r.min.x + 40.0;
    let name = parts::cut(&p, &look.name, W::SemiBold, 14.0, t.text, r.max.x - 14.0 - left);
    p.galley(pos2(left, y - 10.0 - name.size().y / 2.0), name, t.text);
    let kind = parts::text(&p, pos2(left, y + 11.0), Align2::LEFT_CENTER, &look.kind, W::Medium, 12.0, t.subtle);
    let left = kind.max.x + 10.0;
    let detail = parts::cut(&p, &look.detail, W::Mono, 11.5, t.muted, r.max.x - 14.0 - left);
    p.galley(pos2(left, y + 11.0 - detail.size().y / 2.0), detail, t.muted);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
