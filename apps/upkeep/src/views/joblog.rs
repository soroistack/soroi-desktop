//! The card that shows a background job's output. It stays after a failure, until the person closes it.

use eframe::egui::{self, Align, Align2, Id, Layout, Margin, Order, RichText, ScrollArea, Sense, vec2};

use super::packages::spinner;
use crate::app::{App, Run};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(log) = &app.log else { return };
    let since = match &app.run {
        Run::Background { since, .. } => Some(*since),
        _ => None,
    };
    let mut close = false;
    let mut copy = false;
    egui::Area::new(Id::unique("upkeep-joblog"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0))
        .show(ctx, |ui| {
            parts::float_frame(t).fill(t.surface).corner_radius(10).inner_margin(Margin::same(14)).shadow(t.shadow()).show(ui, |ui| {
                ui.set_width(560.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    let p = ui.painter();
                    match log.ok {
                        None => {
                            spinner(p, ui.input(|i| i.time), r.center(), 6.0, t.iris);
                            ctx.request_repaint_after(std::time::Duration::from_millis(100));
                        }
                        Some(_) => parts::icon(p, r.center(), Icon::X, 15.0, t.love),
                    }
                    ui.label(RichText::new(&log.title).font(font(W::SemiBold, 13.5)).color(t.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match since {
                        Some(s) => {
                            ui.label(RichText::new(format!("{} s", s.elapsed().as_secs())).font(font(W::Mono, 11.5)).color(t.muted));
                        }
                        None => {
                            if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Close").clicked() {
                                close = true;
                            }
                        }
                    });
                });
                egui::Frame::NONE.fill(t.base).corner_radius(6).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // show_rows counts this spacing per row, so it must match the rows.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let row = 16.0;
                    ScrollArea::vertical().max_height(row * 11.0).stick_to_bottom(true).auto_shrink([false, true]).show_rows(
                        ui,
                        row,
                        log.lines.len(),
                        |ui, range| {
                            for l in &log.lines[range] {
                                let c = if l.starts_with("error") { t.love } else if l.starts_with("warning") { t.gold } else { t.subtle };
                                ui.allocate_ui_with_layout(vec2(ui.available_width(), row), Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(egui::Label::new(RichText::new(l).font(font(W::Mono, 11.5)).color(c)).truncate());
                                });
                            }
                        },
                    );
                });
                if log.ok.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if parts::button(ui, t, "Copy log", Btn::Secondary, Some(Icon::Copy), None).clicked() {
                            copy = true;
                        }
                    });
                }
            });
        });
    if copy {
        let text = app.log.as_ref().map(|l| l.lines.join("\n")).unwrap_or_default();
        ctx.copy_text(text);
        app.toast(true, "Copied", "The whole log");
    }
    if close {
        app.log = None;
    }
}
