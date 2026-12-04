pub mod board;
pub mod modal;
pub mod new;
pub mod rename;
pub mod settings;
pub mod task;

use eframe::egui::{Align2, Color32, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Screen};
use crate::format::count;
use crate::model::Column;
use crate::theme::parts;
use crate::theme::{Theme, W};

const HINTS_H: f32 = 30.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar(ui, t, app);
    ui.add_space(14.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let body = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - HINTS_H - 6.0));
    let hints = Rect::from_min_max(pos2(rect.min.x, rect.max.y - HINTS_H), rect.max);
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| match app.screen {
        Screen::Board => board::show(ui, t, app),
        Screen::Task(id) => task::show(ui, t, app, id),
    });
    hint_bar(ui, t, app, hints);
}

fn topbar(ui: &mut Ui, t: &Theme, app: &App) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let p = ui.painter().clone();
    let mark = Rect::from_center_size(pos2(r.min.x + 15.0, r.center().y), vec2(30.0, 30.0));
    parts::brand(&p, t, mark);
    let name =
        parts::text(&p, pos2(mark.max.x + 12.0, r.center().y), Align2::LEFT_CENTER, "Dispatch", W::Bold, 20.0, t.text);
    let open = app.visible().len();
    let needs = app.column(Column::NeedsYou).len();
    let mut sub = count(open, "task");
    if needs > 0 {
        sub.push_str(&format!(" \u{00b7} {needs} need{} you", if needs == 1 { "s" } else { "" }));
    }
    parts::text(&p, pos2(name.max.x + 10.0, name.bottom() - 1.0), Align2::LEFT_BOTTOM, &sub, W::Medium, 12.0, t.muted);
    if let Some((five, seven)) = app.limit.filter(|_| r.width() > 760.0) {
        let mut x = r.max.x;
        for (label, v) in [("7 d", seven), ("5 h", five)] {
            let c = if v >= 0.95 {
                t.love
            } else if v >= 0.8 {
                t.gold
            } else {
                t.subtle
            };
            let value = format!("{}%", (v * 100.0).round() as i32);
            let vr = parts::text(
                &p,
                pos2(x, r.center().y),
                Align2::RIGHT_CENTER,
                &value,
                W::MonoMedium,
                12.0,
                t.readable(c, t.base),
            );
            let lr = parts::text(
                &p,
                pos2(vr.min.x - 6.0, r.center().y),
                Align2::RIGHT_CENTER,
                label,
                W::Medium,
                12.0,
                t.muted,
            );
            x = lr.min.x - 18.0;
        }
        parts::text(&p, pos2(x, r.center().y), Align2::RIGHT_CENTER, "Claude use", W::Medium, 12.0, t.muted);
    }
}

fn hint_bar(ui: &mut Ui, t: &Theme, app: &App, r: Rect) {
    let p = ui.painter().clone();
    p.line_segment([r.left_top(), r.right_top()], (1.0, t.hl_low));
    let y = r.center().y + 3.0;
    let ask = app.selected.and_then(|id| app.task(id)).is_some_and(|t| t.ask.is_some());
    let items: Vec<(&str, &str)> = match app.screen {
        Screen::Board => {
            let mut v = vec![("n", "New"), ("Enter", "Open"), ("Tab", "Next that needs you")];
            if ask {
                v.extend([("y", "Allow"), ("a", "Always"), ("d", "Deny")]);
            }
            v.extend([
                ("s", "Start"),
                ("e", "Rename"),
                ("x", "Stop or archive"),
                ("Shift \u{2190}\u{2192}", "Move"),
                (",", "Settings"),
            ]);
            v
        }
        Screen::Task(_) => {
            let mut v = vec![("Esc", "Board"), ("Tab", "Next that needs you"), ("Enter", "Send")];
            if ask {
                v.extend([("y", "Allow"), ("a", "Always"), ("d", "Deny")]);
            }
            v.extend([("e", "Rename"), ("x", "Stop or archive"), (",", "Settings")]);
            v
        }
    };
    let clip = p.with_clip_rect(r);
    parts::hints(&clip, t, pos2(r.min.x, y), &items);
}

/// The color of a card's state: its status dot and status line.
pub fn state_color(t: &Theme, task: &crate::model::Task) -> Color32 {
    use crate::model::Need;
    match (task.column, task.need) {
        (Column::Todo, _) => t.muted,
        (Column::Working, _) => t.iris,
        (Column::NeedsYou, Need::Failed) => t.love,
        (Column::NeedsYou, _) => t.gold,
        (Column::Done, _) => t.foam,
    }
}
