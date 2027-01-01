pub mod agents;
pub mod board;
pub mod find;
pub mod graph;
pub mod looks;
pub mod markdown;
pub mod mcp;
pub mod modal;
pub mod new;
pub mod rename;
pub mod resets;
pub mod search;
pub mod settings;
pub mod skills;
pub mod stats;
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
        Screen::Stats => stats::show(ui, t, app),
    });
    hint_bar(ui, t, app, hints);
}

fn topbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let p = ui.painter().clone();
    let mark = Rect::from_center_size(pos2(r.min.x + 15.0, r.center().y), vec2(30.0, 30.0));
    parts::brand(&p, t, mark);
    let name =
        parts::text(&p, pos2(mark.max.x + 12.0, r.center().y), Align2::LEFT_CENTER, "Dispatch", W::Bold, 20.0, t.text);
    let open = app.visible().len();
    let needs = app.visible().iter().filter(|t| t.column == Column::NeedsYou).count();
    let mut sub = count(open, "task");
    if needs > 0 {
        sub.push_str(&format!(" \u{00b7} {needs} need{} you", if needs == 1 { "s" } else { "" }));
    }
    let sub_r = parts::text(
        &p,
        pos2(name.max.x + 10.0, name.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        &sub,
        W::Medium,
        12.0,
        t.muted,
    );
    let time = ui.input(|i| i.time) as f32;
    for (i, (hit, login)) in usage(&p, t, app, r, sub_r.max.x + 32.0, time).into_iter().enumerate() {
        let resp = ui.interact(hit, eframe::egui::Id::unique(("dispatch-resets-chip", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(eframe::egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            app.open_resets(Some(&login));
        }
    }
}

enum Piece {
    Text(String, W, f32, Color32),
    /// A login's resets: its text, the login a click opens them for, and true when one ends within 4 days (red).
    Resets(String, String, bool),
    Bar(f32, Color32),
    /// A pinging dot: Claude works on a task with this login now.
    Working,
    Gap(f32),
    /// The start and end of one login's box, so logins read as separate groups.
    Open,
    Close,
}

const BOX_PAD: f32 = 10.0;
const DOT_W: f32 = 7.0;

/// Each login's use, like the claude-hud status line: `name 5h ▬▬▬ 16% 1h 30m  7d ▬▬▬ 45%`.
/// Drops reset times, then bars, when the bar has no room. Returns where each login's resets are, to click.
fn usage(p: &eframe::egui::Painter, t: &Theme, app: &App, r: Rect, left: f32, time: f32) -> Vec<(Rect, String)> {
    let now = crate::format::now();
    let several = app.accounts.len() > 1;
    let color = |v: f32| limit_color(t, v);
    for detail in [2, 1, 0] {
        let mut pieces = Vec::new();
        if app.updating {
            pieces.extend([
                Piece::Open,
                Piece::Text("Updating Claude Code\u{2026}".into(), W::Medium, 12.0, t.muted),
                Piece::Close,
            ]);
        } else if let Some(v) = &app.claude_update {
            pieces.extend([
                Piece::Open,
                Piece::Text(format!("Claude Code {v} available"), W::SemiBold, 12.0, t.readable(t.gold, t.surface)),
                Piece::Gap(8.0),
                Piece::Text("Shift U".into(), W::Medium, 11.0, t.muted),
                Piece::Close,
            ]);
        }
        for a in &app.accounts {
            let u = app.usage(&a.name);
            let busy =
                app.visible().iter().filter(|x| app.working(x.id) && app.account_of(x).name == a.name).count();
            if u.is_none() && !several && busy == 0 {
                continue;
            }
            if !pieces.is_empty() {
                pieces.push(Piece::Gap(10.0));
            }
            if several {
                pieces.push(Piece::Open);
                pieces.push(Piece::Text(a.shown().to_string(), W::SemiBold, 13.0, t.text));
                pieces.push(Piece::Gap(if busy > 0 { 7.0 } else { 12.0 }));
            }
            if busy > 0 {
                pieces.push(Piece::Working);
                pieces.push(Piece::Gap(12.0));
            }
            if let Some(r) = app.resets.get(&a.name).filter(|r| r.left > 0) {
                let n = crate::format::count(r.left as usize, "reset");
                let soon = crate::resets::ends_soon(r.use_by, now);
                pieces.push(Piece::Resets(n, a.name.clone(), soon));
                // A reset that ends at midnight reads as the day before: the last day you can use it.
                let by = crate::format::date(r.use_by - 1);
                if detail >= 2 && !by.is_empty() {
                    pieces.push(Piece::Gap(5.0));
                    let c = if soon { t.readable(t.love, t.surface) } else { t.muted };
                    pieces.push(Piece::Text(format!("by {by}"), W::Medium, 11.0, c));
                }
                pieces.push(Piece::Gap(12.0));
            }
            let Some(u) = u else {
                pieces.push(Piece::Text("checking".into(), W::Medium, 11.0, t.muted));
                if several {
                    pieces.push(Piece::Close);
                }
                continue;
            };
            let (five, seven) = u.now(now);
            for (label, v, reset) in [("5h", five, u.five_reset), ("7d", seven, u.seven_reset)] {
                pieces.push(Piece::Text(label.into(), W::Medium, 12.0, t.muted));
                pieces.push(Piece::Gap(6.0));
                if detail >= 1 {
                    pieces.push(Piece::Bar(v, color(v)));
                    pieces.push(Piece::Gap(6.0));
                }
                let pct = format!("{}%", (v * 100.0).round() as i32);
                pieces.push(Piece::Text(pct, W::MonoMedium, 12.0, t.readable(color(v), t.base)));
                // The 5-hour window shows the time left, the 7-day window the day it starts over.
                let left_time =
                    if label == "5h" { crate::format::until(reset, now) } else { crate::format::day_time(reset, now) };
                if detail >= 2 && !left_time.is_empty() {
                    pieces.push(Piece::Gap(6.0));
                    pieces.push(Piece::Text(left_time, W::Medium, 11.0, t.muted));
                }
                pieces.push(Piece::Gap(12.0));
            }
            pieces.pop();
            if several {
                pieces.push(Piece::Close);
            }
        }
        let width = |pc: &Piece| match pc {
            Piece::Text(s, w, size, _) => parts::text_size(p, s, *w, *size).x,
            Piece::Resets(s, ..) => parts::text_size(p, s, W::SemiBold, 11.0).x,
            Piece::Bar(..) => 36.0,
            Piece::Working => DOT_W,
            Piece::Gap(g) => *g,
            Piece::Open | Piece::Close => BOX_PAD,
        };
        let total: f32 = pieces.iter().map(width).sum();
        if pieces.is_empty() || r.max.x - total < left {
            continue;
        }
        let mut x = r.max.x - total;
        let y = r.center().y;
        let mut open = None;
        let mut hits = Vec::new();
        for pc in &pieces {
            match pc {
                Piece::Text(s, w, size, c) => {
                    parts::text(p, pos2(x, y), Align2::LEFT_CENTER, s, *w, *size, *c);
                }
                Piece::Resets(s, login, soon) => {
                    let c = t.readable(if *soon { t.love } else { t.gold }, t.surface);
                    let tr = parts::text(p, pos2(x, y), Align2::LEFT_CENTER, s, W::SemiBold, 11.0, c);
                    hits.push((tr.expand2(vec2(4.0, 6.0)), login.clone()));
                }
                Piece::Bar(v, c) => {
                    let bar = Rect::from_min_size(pos2(x, y - 2.5), vec2(36.0, 5.0));
                    p.rect_filled(bar, 3, t.hl_med);
                    let fill = Rect::from_min_size(bar.min, vec2(36.0 * v.clamp(0.0, 1.0), 5.0));
                    p.rect_filled(fill, 3, *c);
                }
                Piece::Working => {
                    let c = t.readable(t.iris, t.surface);
                    let dot = pos2(x + 3.5, y);
                    p.circle_filled(dot, 3.5, c);
                    let ping = (time * 0.8).fract();
                    p.circle_stroke(dot, 3.5 + 5.0 * ping, (1.5, c.gamma_multiply(0.7 * (1.0 - ping))));
                }
                Piece::Gap(_) => {}
                Piece::Open => open = Some((x, p.add(eframe::egui::Shape::Noop))),
                Piece::Close => {
                    if let Some((x0, idx)) = open.take() {
                        let b = Rect::from_min_max(pos2(x0, y - 13.0), pos2(x + BOX_PAD, y + 13.0));
                        p.set(idx, eframe::egui::epaint::RectShape::filled(b, 7, t.surface));
                    }
                }
            }
            x += width(pc);
        }
        return hits;
    }
    Vec::new()
}

fn hint_bar(ui: &mut Ui, t: &Theme, app: &App, r: Rect) {
    let p = ui.painter().clone();
    p.line_segment([r.left_top(), r.right_top()], (1.0, t.hl_low));
    let y = r.center().y + 3.0;
    let ask = app.selected.and_then(|id| app.task(id)).is_some_and(|t| t.ask.is_some());
    let preview = app.selected.and_then(|id| app.task(id)).is_some_and(|t| {
        !t.previews.is_empty() || (app.editor.is_some() && !t.worktrees.is_empty())
    });
    let held = app.selected.and_then(|id| app.task(id)).is_some_and(|t| !t.job.is_empty());
    let done = app.selected.and_then(|id| app.task(id)).is_none_or(|t| t.column == Column::Done);
    let agents = app.selected.and_then(|id| app.task(id)).is_some_and(|t| !t.agents.is_empty());
    let go_on = app.selected.and_then(|id| app.task(id)).is_some_and(|t| t.cut_off() && !app.in_turn(t.id));
    let signed_out = app.selected.and_then(|id| app.task(id)).is_some_and(|t| t.signed_out() && !app.in_turn(t.id));
    let issue = app.selected.and_then(|id| app.task(id)).is_some_and(|t| app.ticket_failed(t).is_some());
    let go_on = if signed_out {
        Some("Sign in again")
    } else if issue {
        Some("Try the issue again")
    } else {
        go_on.then_some("Resume")
    };
    let archived = app.selected.and_then(|id| app.task(id)).is_some_and(|t| t.archived);
    let items: Vec<(&str, &str)> = match app.screen {
        Screen::Board if ui.memory(|m| m.has_focus(search::field_id())) => {
            vec![("Enter", "Open"), ("\u{2191}\u{2193}", "Choose"), ("Tab", "To the cards"), ("Esc", "Close search")]
        }
        Screen::Board if archived => {
            vec![("Enter", "Open and put back on the board"), ("/", "Search"), ("Esc", "Close search")]
        }
        Screen::Board => {
            let mut v = vec![("c", "Create"), ("Enter", "Open"), ("Tab", "Next that needs you"), ("/", "Search")];
            if app.search.is_some() {
                v.push(("Esc", "Close search"));
            }
            if ask {
                v.extend([("y", "Allow"), ("a", "Always"), ("d", "Deny")]);
            }
            if preview {
                v.push(("p", "Preview"));
            }
            v.push(("t", "Terminal"));
            if agents {
                v.push(("g", "Sub-agents"));
            }
            if held {
                v.insert(0, ("k", "Stop the background job, go on here"));
            }
            if let Some(what) = go_on {
                v.insert(0, ("Ctrl R", what));
            }
            if app.selected.and_then(|id| app.task(id)).is_some_and(|t| !t.started()) {
                v.push(("s", "Start"));
            }
            v.push(("Ctrl Enter", if done { "Back to Needs you" } else { "Mark done" }));
            let live = app.selected.is_some_and(|id| app.running(id));
            v.push(("e", "Rename"));
            if live {
                v.push(("x", "Stop"));
            }
            v.push(("Del", "Archive"));
            if done {
                v.push(("Shift X", "Clean up and delete"));
            }
            if app.accounts.len() > 1 {
                v.push(("u", "Other login"));
            }
            v.push(("m", "MCP servers"));
            if app.resets.values().any(|r| r.left > 0) {
                v.push(("Shift R", "Limit resets"));
            }
            if app.claude_update.is_some() && !app.updating {
                v.push(("Shift U", "Update Claude Code"));
            }
            v.push(("Shift S", "Stats"));
            if app.hits().is_none() {
                v.push(("v", if app.settings.done_graph { "Done as list" } else { "Done as graph" }));
            }
            v.push((",", "Settings"));
            v
        }
        Screen::Stats => {
            vec![("Esc", "Board"), ("Tab \u{2190}\u{2192}", "Time range"), ("1-4", "Pick range"), (",", "Settings")]
        }
        Screen::Task(_) if app.find.is_some() && ui.memory(|m| m.has_focus(find::field_id())) => {
            vec![
                ("Enter \u{2191}", "Older match"),
                ("Shift Enter \u{2193}", "Newer match"),
                ("Tab", "To the reply"),
                ("Esc", "Close search"),
            ]
        }
        Screen::Task(_) => {
            let running = app.selected.is_some_and(|id| app.in_turn(id));
            let esc = if app.find.is_some() { ("Esc", "Close search") } else { ("Esc \u{2190}", "Board") };
            let mut v = vec![esc, ("Enter", "Send")];
            if running && !ask {
                v.push(("Alt Enter", "Send now"));
            }
            if ask {
                v.extend([("y", "Allow"), ("a", "Always"), ("d", "Deny")]);
            }
            if preview {
                v.push(("Ctrl P", "Preview"));
            }
            v.push(("Ctrl T", "Terminal"));
            if agents {
                v.push(("Ctrl G", "Sub-agents"));
            }
            if held {
                v.insert(0, ("Ctrl K", "Stop the background job, go on here"));
            }
            if let Some(what) = go_on {
                v.insert(0, ("Ctrl R", what));
            }
            if app.selected.and_then(|id| app.task(id)).is_some_and(|t| !t.started()) {
                v.push(("Ctrl S", "Start"));
            }
            v.push(("Ctrl Enter", if done { "Back to Needs you" } else { "Mark done" }));
            let unread = app.selected.is_some_and(|id| !app.unread(id).is_empty());
            let up = if unread { "Edit unread message" } else { "Sent messages" };
            v.extend([("\u{2191}", up), ("PgUp PgDn", "Scroll"), ("Ctrl E", "Rename")]);
            if app.selected.is_some_and(|id| app.running(id)) {
                v.push(("Ctrl X", "Stop"));
            }
            if !running {
                v.push(("Ctrl Del", "Archive"));
            }
            if app.accounts.len() > 1 {
                v.push(("Ctrl U", "Other login"));
            }
            v.push(("Ctrl F", "Search in chat"));
            v.push(("Ctrl M", "MCP servers"));
            v.push(("Ctrl ,", "Settings"));
            v
        }
    };
    let clip = p.with_clip_rect(r);
    parts::hints(&clip, t, pos2(r.min.x, y), &items);
}

/// The color of a card's state: its status dot and status line.
/// The context gauge's color. Claude gets worse as its context fills, and compacts when it is full.
pub fn limit_color(t: &Theme, used: f32) -> Color32 {
    if used >= 0.9 {
        t.love
    } else if used >= 0.7 {
        t.gold
    } else {
        t.foam
    }
}

pub fn context_color(t: &Theme, share: f32) -> Color32 {
    if share >= 0.8 {
        t.love
    } else if share >= 0.5 {
        t.gold
    } else {
        t.foam
    }
}

pub fn state_color(t: &Theme, task: &crate::model::Task) -> Color32 {
    color_of(t, task.column, task.need)
}

pub fn color_of(t: &Theme, column: Column, need: crate::model::Need) -> Color32 {
    use crate::model::Need;
    match (column, need) {
        (Column::Working, _) => t.iris,
        (Column::NeedsYou, Need::Failed) => t.love,
        (Column::NeedsYou, Need::Ready) => t.foam,
        (Column::NeedsYou, Need::Unmerged | Need::Unreleased | Need::Review) => t.rose,
        (Column::NeedsYou, _) => t.gold,
        (Column::Done, _) => t.foam,
    }
}
