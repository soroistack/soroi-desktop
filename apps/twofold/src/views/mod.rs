mod footer;
mod header;
mod home;
mod list;
mod pane;

use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Response, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::review::Side;
use crate::theme::parts::{text, text_size};
use crate::theme::{Theme, W, motion};

const GAP: f32 = 8.0;
const FOOTER: f32 = 40.0;

/// A place that copies `value` with a click. Call it before you draw the words on it.
fn copies(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect, id: Id, name: &str, value: &str) -> Response {
    let response = ui.interact(r, id, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
    ui.painter().rect_filled(r.expand2(vec2(5.0, 0.0)), CornerRadius::same(5), t.hl_med.gamma_multiply(hover));
    if response.clicked() {
        ui.ctx().copy_text(value.into());
        app.say(format!("{name} copied."));
    }
    response
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.review.is_none() {
        home::show(ui, t, app);
        return;
    }
    let all = ui.max_rect();
    let list_was_open = app.list_open;
    let top = header::show(ui, t, app, all);
    let panes = Rect::from_min_max(pos2(all.min.x + GAP, top), pos2(all.max.x - GAP, all.max.y - FOOTER));
    match app.flip {
        Some(side) => {
            // The other side stays ready, so a flip takes no time.
            app.place(&ui.ctx().clone(), side.other(), panes);
            app.halves[side.other() as usize].desk.drawn();
            pane::show(ui, t, app, side, panes);
        }
        None => {
            let width = (panes.width() - GAP) / 2.0;
            for side in Side::BOTH {
                let left = panes.min.x + (width + GAP) * side as usize as f32;
                pane::show(ui, t, app, side, Rect::from_min_size(pos2(left, top), vec2(width, panes.height())));
            }
        }
    }
    footer::show(ui, t, app, Rect::from_min_max(pos2(all.min.x, panes.max.y), all.max));
    list::show(ui, t, app, top, list_was_open);
    if let Some((words, strength)) = app.toast() {
        let p = ui
            .ctx()
            .layer_painter(eframe::egui::LayerId::new(eframe::egui::Order::Tooltip, eframe::egui::Id::unique("toast")));
        let size = text_size(&p, words, W::SemiBold, 13.0) + vec2(32.0, 20.0);
        let r = Rect::from_center_size(pos2(all.center().x, panes.max.y - 44.0), size);
        p.add(t.shadow().as_shape(r, CornerRadius::same(10)));
        p.rect_filled(r, CornerRadius::same(10), t.overlay.gamma_multiply(strength));
        text(&p, r.center(), Align2::CENTER_CENTER, words, W::SemiBold, 13.0, t.text.gamma_multiply(strength));
    }
}
