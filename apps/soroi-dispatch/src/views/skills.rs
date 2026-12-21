//! The `/` picker: skills and commands that fit the word you type, over or under the text box.

use eframe::egui::{self, Align2, CornerRadius, Id, Margin, Order, Rect, Sense, pos2, vec2};

use crate::app::{App, SkillMenu};
use crate::theme::parts;
use crate::theme::{Theme, W};

const ROW_H: f32 = 46.0;
const ROWS: usize = 7;
const FOOT_H: f32 = 28.0;

/// Draws `menu` next to `anchor`: above it when `above`, else below. A click puts the skill in the box.
pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App, menu: SkillMenu, anchor: Rect, above: bool) {
    let (pivot, at) = if above {
        (Align2::LEFT_BOTTOM, anchor.left_top() - vec2(0.0, 6.0))
    } else {
        (Align2::LEFT_TOP, anchor.left_bottom() + vec2(0.0, 6.0))
    };
    let w = anchor.width();
    let mut picked = None;
    app.skill_shown = true;
    egui::Area::new(Id::unique("dispatch-skills")).order(Order::Tooltip).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
        parts::float_frame(t).inner_margin(Margin::same(6)).show(ui, |ui| {
            ui.set_width(w - 12.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(note) = &menu.note {
                let (r, _) = ui.allocate_exact_size(vec2(w - 12.0, 34.0), Sense::hover());
                let p = ui.painter().with_clip_rect(r);
                parts::text(&p, r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, note, W::Medium, 12.5, t.muted);
                return;
            }
            let n = menu.skills.len();
            // A window of rows that keeps the selected one in view.
            let first = menu.selected.saturating_sub(ROWS - 1).min(n.saturating_sub(ROWS));
            for (i, s) in menu.skills.iter().enumerate().skip(first).take(ROWS) {
                let (r, resp) = ui.allocate_exact_size(vec2(w - 12.0, ROW_H), Sense::CLICK);
                let on = i == menu.selected;
                if on || resp.hovered() {
                    let fill = if on { Theme::tint(t.iris, 0.22) } else { Theme::tint(t.iris, 0.08) };
                    ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                }
                if resp.clicked() {
                    picked = Some(s.clone());
                }
                let p = ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0)));
                let top = r.min.y + 15.0;
                let src = if s.source.is_empty() {
                    Rect::from_min_max(r.right_top(), r.right_top())
                } else {
                    parts::text(
                        &p,
                        pos2(r.max.x - 10.0, top),
                        Align2::RIGHT_CENTER,
                        &s.source,
                        W::Medium,
                        11.0,
                        t.muted,
                    )
                };
                let name = format!("/{}", s.name);
                let nr =
                    parts::text(&p, pos2(r.min.x + 10.0, top), Align2::LEFT_CENTER, &name, W::MonoMedium, 13.0, t.text);
                if !s.hint.is_empty() {
                    let hp = p.with_clip_rect(p.clip_rect().intersect(Rect::everything_left_of(src.min.x - 12.0)));
                    parts::text(&hp, pos2(nr.max.x + 8.0, top), Align2::LEFT_CENTER, &s.hint, W::Mono, 12.0, t.muted);
                }
                let dw = r.width() - 20.0;
                let g = parts::wrapped(&p, &s.description, W::Medium, 12.0, t.subtle, dw, 1);
                p.galley(pos2(r.min.x + 10.0, r.min.y + 25.0), g, t.subtle);
            }
            let (r, _) = ui.allocate_exact_size(vec2(w - 12.0, FOOT_H), Sense::hover());
            let p = ui.painter().with_clip_rect(r);
            let enter = match menu.skills.get(menu.selected) {
                Some(s) if s.name == crate::skills::MCP => "Open",
                Some(s) if s.hint.is_empty() => "Send",
                _ => "Insert",
            };
            let keys = [("Up Down", "Choose"), ("Tab", "Insert"), ("Enter", enter), ("Esc", "Close")];
            parts::hints(&p, t, r.left_center() + vec2(10.0, 2.0), &keys);
            let count = format!("{} of {}", menu.selected + 1, n);
            parts::text(
                &p,
                r.right_center() + vec2(-10.0, 2.0),
                Align2::RIGHT_CENTER,
                &count,
                W::Medium,
                11.0,
                t.muted,
            );
        });
    });
    if let Some(s) = picked {
        app.pick_skill(ctx, &s, false);
    }
}
