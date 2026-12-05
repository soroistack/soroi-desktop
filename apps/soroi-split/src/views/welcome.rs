use eframe::egui::{self, Align2, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::signin;
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W};
use crate::views::{brand, caption, field, wide_button, wrapped};

/// The first screen: Split keeps its groups in the web app, so it needs a sign-in first.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let w = 380.0_f32.min(full.width() - 48.0);
    let area = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.min.y + (full.height() * 0.2).max(40.0)), vec2(w, full.height()));
    let ctx = ui.ctx().clone();
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        let (mark, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        brand(ui.painter(), mark);
        ui.add_space(4.0);
        let (head, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Share costs with your people", W::SemiBold, 22.0, t.text);
        wrapped(
            ui,
            t,
            "Split keeps your groups in Soroi Split, so everyone in a group sees the same expenses. This app keeps a copy, so it opens fast and works offline.",
            W::Regular,
            13.5,
            t.subtle,
        );
        ui.add_space(8.0);
        if let Some(p) = &app.connect.pending {
            wrapped(ui, t, "Finish signing in in your browser. Split opens your groups when you confirm there.", W::Medium, 13.5, t.text);
            let mut cancel = false;
            ui.horizontal(|ui| {
                if parts::button(ui, t, "Open the browser again", Btn::Secondary, None, None).clicked() {
                    signin::open_url(&p.url);
                }
                cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked();
            });
            if cancel {
                app.connect.pending = None;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else {
            if wide_button(ui, t, "Sign in with Soroi", w).clicked() {
                app.start_connect(&ctx);
            }
            ui.add_space(6.0);
            let open = ui.memory(|m| m.data.get_temp::<bool>(Id::unique("server-open"))).unwrap_or(false);
            if open {
                caption(ui, t, "Server");
                let resp = field(ui, t, "server", &mut app.connect.server, "https://split.soroi.dev", w, true);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    app.start_connect(&ctx);
                }
            } else if parts::button(ui, t, "Use another server", Btn::Ghost, None, None).clicked() {
                ui.memory_mut(|m| m.data.insert_temp(Id::unique("server-open"), true));
            }
        }
        if let Some(e) = &app.connect.error {
            wrapped(ui, t, e, W::Medium, 12.5, t.readable(t.love, t.base));
        }
    });
}
