use std::ops::Range;

use eframe::egui::{self, Align2, Color32, Galley, Id, Margin, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::modal;
use crate::app::App;
use crate::search;
use crate::theme::parts;
use crate::theme::{Theme, W};

const FIELD: egui::Vec2 = vec2(270.0, 36.0);
const COUNT_W: f32 = 96.0;
const PINNED_H: f32 = 70.0;

type Match = Vec<Rect>;

pub fn field_id() -> Id {
    Id::unique("dispatch-find")
}

fn marks_id() -> Id {
    Id::unique("dispatch-find-marks")
}

pub fn bar(ui: &Ui, t: &Theme, app: &mut App, view: Rect) {
    let Some(f) = &mut app.find else { return };
    let at = pos2(view.max.x - FIELD.x - COUNT_W - 16.0, view.min.y - FIELD.y - 30.0);
    egui::Area::new(Id::unique("dispatch-find-bar")).order(egui::Order::Foreground).fixed_pos(at).show(
        ui.ctx(),
        |ui| {
            parts::float_frame(t).inner_margin(Margin::same(8)).show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(FIELD.x + COUNT_W, FIELD.y), Sense::hover());
                let focus = std::mem::take(&mut f.focus);
                ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(r.min, FIELD)), |ui| {
                    modal::line(ui, t, field_id(), &mut f.query, "Search in this chat", false, focus);
                });
                let count = match f.count {
                    _ if f.query.trim().is_empty() => return,
                    0 => "No match".into(),
                    n => format!("{} of {n}", f.at + 1),
                };
                let at = r.right_center() - vec2(6.0, 0.0);
                parts::text(ui.painter(), at, Align2::RIGHT_CENTER, &count, W::Medium, 12.0, t.subtle);
            });
        },
    );
}

pub fn start(ui: &Ui, t: &Theme, app: &App) {
    let needle = app.find.as_ref().map(|f| f.query.trim().to_lowercase()).unwrap_or_default();
    ui.data_mut(|d| {
        d.insert_temp(marks_id(), (needle, Theme::tint(t.gold, 0.35)));
        d.remove_temp::<Vec<Match>>(marks_id());
    });
}

pub fn mark(ui: &Ui, pos: Pos2, galley: &Galley) {
    let Some((needle, color)) = ui.data(|d| d.get_temp::<(String, Color32)>(marks_id())) else { return };
    let text = galley.text();
    let (mut byte, mut char) = (0, 0);
    let mut found: Vec<Match> = Vec::new();
    for r in search::ranges(text, &needle) {
        char += text[byte..r.start].chars().count();
        byte = r.start;
        let m = rects(galley, pos, char..char + text[r].chars().count());
        for r in &m {
            ui.painter().rect_filled(*r, 3, color);
        }
        if !m.is_empty() {
            found.push(m);
        }
    }
    if !found.is_empty() {
        ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<Match>>(marks_id()).extend(found));
    }
}

fn rects(galley: &Galley, pos: Pos2, chars: Range<usize>) -> Match {
    let mut out = Vec::new();
    let mut first = 0;
    for row in &galley.rows {
        let n = row.glyphs.len();
        let (from, to) = (chars.start.max(first), chars.end.min(first + n));
        if from < to {
            let (a, b) = (&row.glyphs[from - first], &row.glyphs[to - 1 - first]);
            let y = row.rect().y_range();
            let x = row.pos.x + a.pos.x..=row.pos.x + b.pos.x + b.advance_width;
            out.push(Rect::from_x_y_ranges(x, y).translate(pos.to_vec2()));
        }
        first += n + usize::from(row.ends_with_newline);
    }
    out
}

pub fn settle(ui: &Ui, t: &Theme, app: &mut App, view: Rect) {
    let Some(f) = &mut app.find else { return };
    let found = ui.data_mut(|d| d.remove_temp::<Vec<Match>>(marks_id())).unwrap_or_default();
    let (offset, height, content) = app.log_view;
    let y = |m: &Match| m[0].min.y - view.min.y + offset;
    let typed = f.found_for != f.query;
    let moved = typed || f.step != 0;
    if typed {
        f.found_for = f.query.clone();
        f.at = found.iter().rposition(|m| y(m) <= f.from).unwrap_or(0);
    } else if f.step != 0 {
        f.at = (f.at as isize + f.step).rem_euclid(found.len().max(1) as isize) as usize;
    }
    f.count = found.len();
    f.at = f.at.min(f.count.saturating_sub(1));
    if moved {
        ui.ctx().request_repaint();
    }
    let step = std::mem::take(&mut f.step);
    let Some(m) = found.get(f.at) else { return };
    if step != 0 {
        f.from = y(m);
    }
    let clear = Rect::from_min_max(view.min + vec2(0.0, PINNED_H), view.max);
    if moved && !clear.contains_rect(Rect::from_x_y_ranges(view.x_range(), m[0].y_range())) {
        app.log_scroll = Some((y(m) - height * 0.4).clamp(0.0, (content - height).max(0.0)));
    }
    let p = ui.painter().with_clip_rect(view);
    for r in m {
        p.rect(*r, 3, Theme::tint(t.gold, 0.25), Stroke::new(1.5, t.gold), egui::StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_words_across_styles_rows_and_blocks() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::views::markdown::install_font(&ctx);
        let text = "Fix the **Login** bug\n\n- login bug in a list\n\n```\nlog\nÕUN login bug\n```";
        let mut found = Vec::new();
        for width in [700.0, 130.0] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                ui.data_mut(|d| d.insert_temp(marks_id(), ("login bug".to_string(), Color32::GOLD)));
                crate::views::markdown::show(ui, &Theme::MAIN, text, 16.0, Color32::WHITE);
                found.push(ui.data_mut(|d| d.remove_temp::<Vec<Match>>(marks_id())).unwrap_or_default());
            });
            out.textures_delta.clear();
        }
        let wide = &found[0];
        assert_eq!(wide.iter().map(Vec::len).collect::<Vec<_>>(), vec![1, 1, 1]);
        assert!(wide.windows(2).all(|w| w[0][0].min.y < w[1][0].min.y));
        let narrow = found.last().unwrap();
        assert_eq!(narrow.len(), 3);
        assert!(narrow.iter().any(|m| m.len() == 2));
    }
}
