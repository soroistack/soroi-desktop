use eframe::egui::{self, Align2, Id, Margin, Order, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    if !app.dirty() && app.busy != Some("Applying") {
        return;
    }
    let count = app.changes();
    let mut act = None;
    egui::Area::new(Id::unique("pending-bar")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -22.0)).show(ctx, |ui| {
        parts::float_frame(t).inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, t.gold);
                let msg = match (app.busy, count) {
                    (Some(b), _) => b.to_string(),
                    (None, 1) => "1 change".into(),
                    (None, n) => format!("{n} changes"),
                };
                label(ui, &msg, W::SemiBold, 13.0, t.text);
                if ctx.content_rect().width() >= 600.0 {
                    let hint = if app.needs_root() { "Apply asks for your password" } else { "Nothing changes until you apply" };
                    label(ui, hint, W::Medium, 12.0, t.muted);
                }
                ui.add_space(12.0);
                if app.busy.is_some() {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::hover());
                    parts::spinner(ui.painter(), r.center(), 6.0, t.iris, ui.input(|i| i.time));
                    return;
                }
                if parts::button(ui, t, "Undo all", Btn::Ghost, None, Some("Esc")).clicked() {
                    act = Some(false);
                }
                if parts::button(ui, t, "Apply", Btn::Primary, Some(Icon::Check), Some("Enter")).clicked() {
                    act = Some(true);
                }
            });
        });
    });
    match act {
        Some(true) => app.apply(ctx),
        Some(false) => app.reset(),
        None => {}
    }
}

fn label(ui: &mut Ui, s: &str, w: W, size: f32, c: egui::Color32) {
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, s, w, size);
    let (r, _) = ui.allocate_exact_size(ts, Sense::hover());
    parts::text(&p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, s, w, size, c);
}
