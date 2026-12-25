use std::time::Instant;

use eframe::egui::{self, Align, Align2, CornerRadius, Id, Layout, Margin, Order, Rect, Sense, Ui, pos2, vec2};

use crate::app::{App, CONFIRM_SECS};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    if app.confirm.is_some() {
        confirm(ctx, t, app);
    } else if app.dirty() || app.busy == Some("Applying") {
        pending(ctx, t, app);
    }
}

fn pending(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let count = app.draft.iter().filter(|(n, _)| app.changed(n)).count();
    let mut act = None;
    egui::Area::new(Id::unique("pending-bar"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -22.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, t.gold);
                    let msg = match (app.busy, count) {
                        (Some(b), _) => b.to_string(),
                        (None, 1) => "1 screen changed".into(),
                        (None, n) => format!("{n} screens changed"),
                    };
                    label(ui, &msg, W::SemiBold, 13.0, t.text);
                    if ctx.content_rect().width() >= 640.0 {
                        label(ui, "Nothing moves until you apply", W::Medium, 12.0, t.muted);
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

fn confirm(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(c) = &app.confirm else { return };
    let left = c.until.saturating_duration_since(Instant::now()).as_secs_f32();
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("confirm-shade")).order(Order::Middle).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(110));
    });
    let mut act = None;
    egui::Area::new(Id::unique("confirm"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            parts::float_frame(t).fill(t.surface).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(layout::dialog_width(ctx, 420.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                label(ui, "Keep this layout?", W::Bold, 17.0, t.text);
                let secs = left.ceil() as u32;
                let msg = format!("The old layout comes back in {secs} s unless you keep this one.");
                label(ui, &msg, W::Medium, 12.5, t.subtle);
                label(ui, "Keep also saves it, so it comes back after a restart.", W::Medium, 12.5, t.muted);
                ui.add_space(8.0);
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                meter(ui, t, bar, left / CONFIRM_SECS as f32);
                ui.add_space(14.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if parts::button(ui, t, "Keep", Btn::Primary, Some(Icon::Check), Some("Enter")).clicked() {
                        act = Some(true);
                    }
                    if parts::button(ui, t, "Revert", Btn::Secondary, Some(Icon::Undo), Some("Esc")).clicked() {
                        act = Some(false);
                    }
                });
            });
        });
    match act {
        Some(true) => app.keep(ctx),
        Some(false) => app.revert(ctx),
        None => {}
    }
}

fn meter(ui: &Ui, t: &Theme, r: Rect, frac: f32) {
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(2), t.hl_low.lerp_to_gamma(t.overlay, 0.4));
    let w = r.width() * frac.clamp(0.0, 1.0);
    p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), CornerRadius::same(2), t.iris);
}

fn label(ui: &mut Ui, s: &str, w: W, size: f32, c: egui::Color32) {
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, s, w, size);
    let (r, _) = ui.allocate_exact_size(ts, Sense::hover());
    parts::text(&p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, s, w, size, c);
}
