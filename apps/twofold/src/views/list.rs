use eframe::egui::{Align2, Area, CornerRadius, CursorIcon, Id, Order, ScrollArea, Sense, Ui, pos2, vec2};

use super::{GAP, header::verdict_color};
use crate::app::App;
use crate::notes::Verdict;
use crate::review::Side;
use crate::theme::parts::{cut, float_frame, text};
use crate::theme::{Theme, W, motion};

const WIDTH: f32 = 420.0;
const ROW: f32 = 36.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, top: f32, was_open: bool) {
    if !app.list_open {
        return;
    }
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let width = WIDTH.min(screen.width() - 4.0 * GAP);
    let mut go = None;
    let area =
        Area::new(Id::unique("changes")).order(Order::Foreground).fixed_pos(pos2(screen.min.x + GAP * 2.0, top + 4.0));
    let shown = area.show(&ctx, |ui| {
        float_frame(t).inner_margin(6).show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 1.0;
            ScrollArea::vertical().max_height(screen.max.y - top - 90.0).show(ui, |ui| {
                for i in 0..app.count() {
                    let Some(change) = app.review.as_ref().map(|r| &r.changes[i]) else { return };
                    let (r, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
                    let response = response.on_hover_cursor(CursorIcon::PointingHand);
                    let hover = motion::toggle(&ctx, response.id.with("hover"), response.hovered());
                    let lit = if i == app.at { 1.0 } else { hover * 0.6 };
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::same(8), t.hl_med.gamma_multiply(lit));
                    let verdict = app.notes.of(&change.title);
                    let color = verdict_color(t, &verdict).unwrap_or(t.hl_high);
                    p.circle_filled(pos2(r.min.x + 16.0, r.center().y), 4.0, color);
                    let kind = match (&change.sides[0], &change.sides[Side::After as usize]) {
                        (None, Some(_)) => "New",
                        (Some(_), None) => "Removed",
                        (None, None) => "Not visible",
                        _ => match verdict {
                            Verdict::Fix(_) => "Needs work",
                            _ => "",
                        },
                    };
                    let k = text(
                        p,
                        pos2(r.max.x - 12.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        kind,
                        W::Medium,
                        12.0,
                        t.muted,
                    );
                    cut(
                        p,
                        pos2(r.min.x + 32.0, r.center().y),
                        &change.title,
                        W::Medium,
                        13.5,
                        t.text,
                        k.min.x - r.min.x - 44.0,
                    );
                    if response.clicked() {
                        go = Some(i);
                    }
                }
            });
        });
    });
    if let Some(i) = go {
        app.go(i);
        app.list_open = false;
    } else if was_open && shown.response.clicked_elsewhere() {
        app.list_open = false;
    }
}
