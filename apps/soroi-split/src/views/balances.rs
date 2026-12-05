use eframe::egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::money::{format_money, settle_plan};
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W};
use crate::views::{net_color, wrapped};

/// Who is up and who is down in the group, and the fewest payments that even it out.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(g) = app.group().cloned() else { return };
    let balances = g.balances();
    let plan = settle_plan(&balances);
    let biggest = balances.iter().map(|b| b.1.abs()).max().unwrap_or(0).max(1);
    let mut record = None;
    let r = ui.max_rect();
    let area = Rect::from_min_max(r.min + vec2(20.0, 20.0), r.max - vec2(20.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ScrollArea::vertical().id_salt("balances").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let w = ui.available_width();
            heading(ui, t, "Balances");
            for (id, net) in &balances {
                let (row, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
                let p = ui.painter();
                let name = g.name_of(id);
                parts::text(p, pos2(row.min.x, row.min.y + 13.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.text);
                let (label, color) = match net.signum() {
                    1 => (format!("gets back {}", format_money(*net, &g.currency)), net_color(t, *net, t.surface)),
                    -1 => (format!("owes {}", format_money(-net, &g.currency)), net_color(t, *net, t.surface)),
                    _ => ("even".to_string(), t.muted),
                };
                parts::text(p, pos2(row.max.x, row.min.y + 13.0), Align2::RIGHT_CENTER, &label, W::Medium, 12.5, color);
                let track = Rect::from_min_size(pos2(row.min.x, row.min.y + 28.0), vec2(w, 6.0));
                p.rect_filled(track, CornerRadius::same(3), t.hl_low);
                let frac = (net.abs() as f32 / biggest as f32).clamp(0.0, 1.0);
                if frac > 0.0 {
                    let fill = Rect::from_min_size(track.min, vec2((w * frac).max(6.0), 6.0));
                    p.rect_filled(fill, CornerRadius::same(3), if *net > 0 { t.foam } else { t.love });
                }
            }
            ui.add_space(14.0);
            heading(ui, t, "Settle up");
            if plan.is_empty() {
                wrapped(ui, t, "Everyone is even.", W::Regular, 13.0, t.muted);
            }
            for (i, tr) in plan.iter().enumerate() {
                let (row, _) = ui.allocate_exact_size(vec2(w, 52.0), Sense::hover());
                ui.painter().rect_filled(row, CornerRadius::same(8), t.base);
                let p = ui.painter();
                let line = format!("{} pays {}", g.name_of(&tr.from), g.name_in(&tr.to));
                parts::text(p, pos2(row.min.x + 12.0, row.min.y + 17.0), Align2::LEFT_CENTER, &line, W::Medium, 12.5, t.subtle);
                parts::text(p, pos2(row.min.x + 12.0, row.min.y + 35.0), Align2::LEFT_CENTER, &format_money(tr.amount, &g.currency), W::SemiBold, 14.0, t.text);
                let btn = Rect::from_min_max(pos2(row.max.x - 92.0, row.min.y + 11.0), pos2(row.max.x - 10.0, row.max.y - 11.0));
                let clicked = ui
                    .scope_builder(UiBuilder::new().max_rect(btn).layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center)), |ui| {
                        parts::button(ui, t, "Record", Btn::Secondary, None, None)
                    })
                    .inner
                    .on_hover_text("Record this payment, after it was made")
                    .clicked();
                if clicked {
                    record = Some(i);
                }
            }
            ui.add_space(10.0);
            wrapped(ui, t, "Split does not move money. Pay as you like, then record it here.", W::Regular, 12.0, t.muted);
            ui.add_space(20.0);
        });
    });
    if let Some(i) = record {
        app.open_payment(plan.get(i));
    }
}

fn heading(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, s, W::SemiBold, 12.0, t.subtle);
}
