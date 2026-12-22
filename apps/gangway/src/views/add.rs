use eframe::egui::{self, Align2, Color32, Id, Margin, Order, Rect, Sense, Ui, pos2, vec2};

use super::field;
use crate::app::App;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("add-shade")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0, Color32::from_black_alpha(if t.dark { 110 } else { 60 }));
    });
    let mut cancel = false;
    let mut submit = false;
    let path = app.snap.as_ref().map_or_else(crate::config::default_path, |s| s.config_path.clone());
    let Some(form) = &mut app.add else { return };
    egui::Area::new(Id::unique("add-host"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -20.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(layout::dialog_width(ctx, 460.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                let p = ui.painter().clone();
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "Add a host", W::Bold, 17.0, t.text);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                let note = format!("Gangway adds a Host block at the end of {}", crate::format::tilde(&path));
                let g = layout::cut(&p, &note, W::Medium, 12.0, t.muted, r.width());
                p.galley(Align2::LEFT_CENTER.anchor_size(r.left_center(), g.size()).min, g, t.muted);
                ui.add_space(14.0);
                let d = &mut form.draft;
                let first = std::mem::take(&mut form.focus_first);
                let rows: [(&str, &mut String, &str, Icon); 6] = [
                    ("Name", &mut d.name, "web-prod, what you type after ssh", Icon::Server),
                    ("Address", &mut d.address, "example.com or 203.0.113.5", Icon::Globe),
                    ("User", &mut d.user, "Your own user name when empty", Icon::Terminal),
                    ("Port", &mut d.port, "22", Icon::Link),
                    ("Key file", &mut d.key, "~/.ssh/id_ed25519, or empty for any key", Icon::Key),
                    ("Note", &mut d.note, "Shown under the name", Icon::Edit),
                ];
                for (i, (label, text, hint, ic)) in rows.into_iter().enumerate() {
                    row(ui, t, label, text, hint, ic, i == 0 && first);
                }
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                if let Some(e) = &form.error {
                    let c = t.readable(t.love, t.overlay);
                    let g = layout::cut(&p, e, W::Medium, 12.0, c, r.width());
                    p.galley(Align2::LEFT_CENTER.anchor_size(r.left_center(), g.size()).min, g, c);
                }
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 32.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        submit |=
                            parts::button(ui, t, "Add host", Btn::Primary, Some(Icon::Plus), Some("Enter")).clicked();
                        cancel |= parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
                    },
                );
            });
        });
    if cancel {
        app.add = None;
    } else if submit {
        app.submit_add();
    }
}

fn row(ui: &mut Ui, t: &Theme, label: &str, text: &mut String, hint: &str, ic: Icon, focus: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let p = ui.painter().clone();
    parts::text(&p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.subtle);
    let rect = Rect::from_min_max(pos2(r.min.x + 90.0, r.min.y + 5.0), pos2(r.max.x, r.max.y - 5.0));
    let resp = field(ui, t, rect, Id::unique("add-field").with(label), text, hint, ic);
    if focus {
        resp.request_focus();
    }
}
