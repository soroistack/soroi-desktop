use eframe::egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::state_color;
use crate::app::App;
use crate::format;
use crate::model::{Column, Need, Task};
use crate::theme::parts;
use crate::theme::{Theme, W};

const GAP: f32 = 14.0;
const PAD: f32 = 14.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    if app.visible().is_empty() {
        empty(ui, t, rect);
        return;
    }
    let w = (rect.width() - GAP * 3.0) / 4.0;
    let mut clicked = None;
    let mut opened = None;
    for (i, c) in Column::ALL.into_iter().enumerate() {
        let x = rect.min.x + i as f32 * (w + GAP);
        let col = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
        ui.scope_builder(UiBuilder::new().max_rect(col), |ui| {
            let (c1, o1) = column(ui, t, app, c, col);
            clicked = clicked.or(c1);
            opened = opened.or(o1);
        });
    }
    app.scroll_to_selected = false;
    if let Some(id) = clicked {
        app.selected = Some(id);
    }
    if let Some(id) = opened {
        app.open(id);
    }
}

fn empty(ui: &mut Ui, t: &Theme, r: Rect) {
    let p = ui.painter();
    let c = r.center() - vec2(0.0, 40.0);
    parts::text(p, c, Align2::CENTER_BOTTOM, "No tasks yet", W::Bold, 18.0, t.text);
    let line = "Press n and tell Claude what to do. The card moves by itself and tells you when it needs you.";
    parts::text(p, c + vec2(0.0, 10.0), Align2::CENTER_TOP, line, W::Medium, 13.0, t.muted);
    let k = parts::kbd_size(p, "n");
    parts::kbd(p, t, c + vec2(-k.x / 2.0, 52.0), "n");
}

/// One column. Returns a clicked and a double-clicked card.
fn column(ui: &mut Ui, t: &Theme, app: &App, c: Column, rect: Rect) -> (Option<u64>, Option<u64>) {
    let cards = app.column(c);
    let p = ui.painter().clone();
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), 30.0));
    let hot = c == Column::NeedsYou && !cards.is_empty();
    let hc = if hot { t.readable(t.gold, t.base) } else { t.subtle };
    let lr =
        parts::text(&p, pos2(head.min.x + 2.0, head.center().y), Align2::LEFT_CENTER, c.label(), W::SemiBold, 13.0, hc);
    if !cards.is_empty() {
        let n = cards.len().to_string();
        if hot {
            parts::tag(&p, t, pos2(lr.max.x + 8.0, head.center().y), &n, t.gold);
        } else {
            parts::text(&p, pos2(lr.max.x + 8.0, head.center().y), Align2::LEFT_CENTER, &n, W::Medium, 12.0, t.muted);
        }
    }
    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 6.0), rect.max);
    p.rect_filled(body, CornerRadius::same(12), t.surface.gamma_multiply(if t.dark { 0.55 } else { 0.7 }));
    if cards.is_empty() {
        let note = match c {
            Column::Todo => "n adds a task",
            Column::Working => "Nothing runs",
            Column::NeedsYou => "Nothing needs you",
            Column::Done => "Finished tasks land here",
        };
        parts::text(
            &p,
            pos2(body.center().x, body.min.y + 34.0),
            Align2::CENTER_CENTER,
            note,
            W::Medium,
            12.0,
            t.muted,
        );
        return (None, None);
    }
    let inner = body.shrink(8.0);
    let mut clicked = None;
    let mut opened = None;
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt(("col", c.key())).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let now = format::now();
            let start = app.settings.folder_path();
            let at = At { now, start: &start };
            let several = app.accounts.len() > 1;
            for task in cards {
                let selected = app.selected == Some(task.id);
                let login = several.then(|| app.account_of(task).name.as_str());
                let r = card(ui, t, task, selected, app.running(task.id), &at, login);
                if selected && app.scroll_to_selected {
                    r.scroll_to_me(None);
                }
                if r.double_clicked() {
                    opened = Some(task.id);
                } else if r.clicked() {
                    clicked = Some(task.id);
                }
            }
        });
    });
    (clicked, opened)
}

/// What every card on the board shares: the time now and the start folder from Settings.
struct At<'a> {
    now: i64,
    start: &'a std::path::Path,
}

/// `login`: the task's login name, shown when there is more than one.
fn card(
    ui: &mut Ui,
    t: &Theme,
    task: &Task,
    selected: bool,
    running: bool,
    at: &At,
    login: Option<&str>,
) -> eframe::egui::Response {
    let (now, start) = (at.now, at.start);
    let w = ui.available_width();
    let p = ui.painter().clone();
    let text_w = w - PAD * 2.0;
    let title = parts::wrapped(&p, &task.title, W::SemiBold, 14.0, t.text, text_w, 2);
    let color = state_color(t, task);
    let (status, sc) = match task.column {
        Column::Todo => ("s starts it".to_string(), t.muted),
        Column::Working => (task.status.clone(), t.subtle),
        _ => (task.status.clone(), t.readable(color, t.surface)),
    };
    let dot = task.column != Column::Todo;
    let sw = if dot { text_w - 14.0 } else { text_w };
    let status = parts::wrapped(&p, &status, W::Medium, 12.0, sc, sw, 2);
    let ask = selected && task.ask.is_some();
    let h = PAD + 14.0 + 8.0 + title.size().y + 6.0 + status.size().y + if ask { 30.0 } else { 0.0 } + PAD;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let fill = if selected { t.overlay } else { t.surface };
    let stroke = if selected { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_low) };
    p.rect(r, CornerRadius::same(10), fill, stroke, StrokeKind::Inside);
    let x = r.min.x + PAD;
    let mut y = r.min.y + PAD;
    let mut right = r.max.x - PAD;
    let age = format::ago(task.updated, now);
    let ar = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, &age, W::Medium, 11.0, t.muted);
    right = ar.min.x - 8.0;
    if let Some(name) = login {
        let lr = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, name, W::MonoMedium, 11.0, t.subtle);
        right = lr.min.x - 8.0;
    }
    if task.need == Need::Failed {
        let fr = parts::text(
            &p,
            pos2(right, y + 7.0),
            Align2::RIGHT_CENTER,
            "failed",
            W::SemiBold,
            11.0,
            t.readable(t.love, fill),
        );
        right = fr.min.x - 8.0;
    }
    // Tasks in the start folder from Settings show no folder. Others show its name, cut before the age.
    if task.cwd != start {
        parts::folder(&p, pos2(x + 6.0, y + 7.0), 12.0, t.muted);
        let clip = Rect::from_min_max(pos2(x + 17.0, r.min.y), pos2(right, r.max.y));
        let folder = format::folder_name(&task.cwd);
        let pc = p.with_clip_rect(clip);
        parts::text(&pc, pos2(x + 17.0, y + 7.0), Align2::LEFT_CENTER, &folder, W::MonoMedium, 11.0, t.muted);
    }
    y += 14.0 + 8.0;
    p.galley(pos2(x, y), title.clone(), t.text);
    y += title.size().y + 6.0;
    let sx = if dot {
        let pulse = 0.55 + 0.45 * ((ui.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5);
        let c = if running { color.gamma_multiply(pulse) } else { color };
        p.circle_filled(pos2(x + 4.0, y + 8.0), 3.5, c);
        x + 14.0
    } else {
        x
    };
    p.galley(pos2(sx, y), status.clone(), sc);
    y += status.size().y;
    if ask {
        parts::hints(&p, t, pos2(x, y + 18.0), &[("y", "Allow"), ("a", "Always"), ("d", "Deny")]);
    }
    resp
}
