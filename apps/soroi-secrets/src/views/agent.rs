//! The approval window for an AI agent's trash or undo request.

use eframe::egui::{self, Sense, ViewportBuilder, ViewportId, vec2};

use crate::app::App;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

pub fn window(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(asked) = app.relay.waiting.first() else {
        return;
    };
    let summary = asked.summary.clone();
    let more = app.relay.waiting.len() - 1;
    let builder = ViewportBuilder::default()
        .with_title("An AI agent asks")
        .with_app_id("soroi-secrets")
        .with_inner_size([440.0, 250.0])
        .with_resizable(false);
    let mut decision = None;
    ctx.show_viewport_immediate(
        ViewportId::from_hash_of("secrets-agent"),
        builder,
        |ui, _| {
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                decision = Some(false);
                return;
            }
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, t.base);
            ui.scope_builder(egui::UiBuilder::new().max_rect(full.shrink(22.0)), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                parts::heading(ui, t, "An AI agent asks", 17.0);
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    parts::icon(ui.painter(), rect.center(), Icon::Terminal, 18.0, t.iris);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&summary)
                                .font(crate::theme::font(W::Regular, 14.0))
                                .color(t.text),
                        )
                        .wrap(),
                    );
                });
                parts::small(
                    ui,
                    t,
                    "Allow it only if you asked the agent for this. History keeps every version.",
                );
                if more > 0 {
                    parts::small(ui, t, &format!("{more} more request(s) wait."));
                }
                ui.horizontal(|ui| {
                    if parts::button(ui, t, "Allow", Btn::Primary, Some(Icon::Check)).clicked() {
                        decision = Some(true);
                    }
                    if parts::button(ui, t, "Decline", Btn::Secondary, Some(Icon::X)).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        decision = Some(false);
                    }
                });
            });
        },
    );
    if let Some(allow) = decision {
        app.relay
            .decide(app.cloud.conn.as_ref(), app.session.as_mut(), allow);
    }
}
