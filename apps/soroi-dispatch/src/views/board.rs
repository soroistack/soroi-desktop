use eframe::egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{graph, search, state_color};
use crate::app::App;
use crate::format;
use crate::model::{Column, Need, Task};
use crate::search::Hit;
use crate::theme::parts;
use crate::theme::{Theme, W};
use crate::ticket::{Issue, State};

const GAP: f32 = 14.0;
const PAD: f32 = 14.0;
const HEAD_H: f32 = 30.0;
/// The narrowest a column gets before the board wraps.
const MIN_COL: f32 = 250.0;
/// The key of the one scroll area in a narrow window.
const STACKED: &str = "stacked";
/// The live graph's height in a narrow window.
const GRAPH_H: f32 = 460.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.search.is_some() {
        search::bar(ui, t, app);
        ui.add_space(GAP);
    }
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let ids: Vec<u64> = app.visible().iter().map(|t| t.id).collect();
    for id in ids {
        app.read_worktrees(id);
    }
    if app.visible().is_empty() && app.hits().is_none() {
        empty(ui, t, rect);
        return;
    }
    // Narrow windows put the columns one under the other.
    let n = Column::ALL.len();
    let per_row = if rect.width() >= n as f32 * MIN_COL + (n - 1) as f32 * GAP { n } else { 1 };
    app.per_row = per_row;
    let rows = n / per_row;
    let w = (rect.width() - GAP * (per_row - 1) as f32) / per_row as f32;
    // The live graph takes the room the cards can spare.
    let graph = app.graph_on();
    // A search shows cards in the graph's place, with the same column widths.
    let wide_done = app.settings.done_graph;
    let w = if wide_done && per_row > 1 { (w * 0.84).max(MIN_COL) } else { w };
    let h = (rect.height() - GAP * (rows - 1) as f32) / rows as f32;
    let mut clicked = None;
    let mut opened = None;
    let page = app.board_page.take();
    // Without a selected card, PgDn scrolls every column.
    let paged = app.selected.and_then(|id| app.place(id)).map(|(ci, _)| Column::ALL[ci]);
    let jump = move |app: &App, key: &str| page.and_then(|p| app.board_views.get(key).map(|v| p.offset(*v)));
    if per_row == 1 {
        let view;
        (clicked, opened, view) = stacked(ui, t, app, rect, jump(app, STACKED));
        app.board_views.insert(STACKED, view);
    }
    for (i, c) in Column::ALL.into_iter().enumerate().filter(|_| per_row > 1) {
        let (cx, cy) = ((i % per_row) as f32, (i / per_row) as f32);
        let mut col = Rect::from_min_size(pos2(rect.min.x + cx * (w + GAP), rect.min.y + cy * (h + GAP)), vec2(w, h));
        if c == Column::Done && wide_done {
            col.max.x = rect.max.x;
        }
        if c == Column::Done && graph {
            let head = Rect::from_min_size(col.min, vec2(col.width(), HEAD_H));
            graph_heading(ui, t, app, head);
            let body = Rect::from_min_max(pos2(col.min.x, head.max.y + 6.0), col.max);
            let (c1, o1) = graph::show(ui, t, app, body, column_fill(t));
            clicked = clicked.or(c1);
            opened = opened.or(o1);
            switch(ui, t, app, head);
            continue;
        }
        let to = if paged.is_none_or(|p| p == c) { jump(app, c.key()) } else { None };
        let (c1, o1, view) =
            ui.scope_builder(UiBuilder::new().max_rect(col), |ui| column(ui, t, app, c, col, to)).inner;
        clicked = clicked.or(c1);
        opened = opened.or(o1);
        match view {
            Some(v) => app.board_views.insert(c.key(), v),
            None => app.board_views.remove(c.key()),
        };
        if c == Column::Done {
            switch(ui, t, app, Rect::from_min_size(col.min, vec2(col.width(), HEAD_H)));
        }
    }
    app.scroll_to_selected = false;
    if let Some(id) = clicked {
        app.selected = Some(id);
    }
    if let Some(id) = opened {
        app.open(id);
    }
}

fn graph_heading(ui: &Ui, t: &Theme, app: &App, head: Rect) {
    let p = ui.painter().with_clip_rect(Rect::from_min_max(head.min, head.max - vec2(90.0, 0.0)));
    let at = pos2(head.min.x + 2.0, head.center().y);
    let r = parts::text(&p, at, Align2::LEFT_CENTER, "Live", W::SemiBold, 13.0, t.subtle);
    let at = pos2(r.max.x + 8.0, at.y);
    parts::text(&p, at, Align2::LEFT_CENTER, &graph::stats(app), W::Medium, 12.0, t.muted);
}

/// Switches Done between list and graph. A search always lists.
fn switch(ui: &mut Ui, t: &Theme, app: &mut App, head: Rect) {
    if app.hits().is_none() && graph::switch(ui, t, head, app.settings.done_graph) {
        app.toggle_graph();
    }
}

fn empty(ui: &mut Ui, t: &Theme, r: Rect) {
    let p = ui.painter();
    let c = r.center() - vec2(0.0, 40.0);
    parts::text(p, c, Align2::CENTER_BOTTOM, "No tasks yet", W::Bold, 18.0, t.text);
    let line = "Press c and tell Claude what to do. The card moves by itself and tells you when it needs you.";
    parts::text(p, c + vec2(0.0, 10.0), Align2::CENTER_TOP, line, W::Medium, 13.0, t.muted);
    let k = parts::kbd_size(p, "c");
    parts::kbd(p, t, c + vec2(-k.x / 2.0, 52.0), "c");
}

/// The scroll position, view height and content height of a scroll area.
type View = (f32, f32, f32);

/// One column, scrolled to `to` when it is set. Returns a clicked and a double-clicked card, and the scroll view.
fn column(
    ui: &mut Ui,
    t: &Theme,
    app: &App,
    c: Column,
    rect: Rect,
    to: Option<f32>,
) -> (Option<u64>, Option<u64>, Option<View>) {
    let cards = app.column(c);
    let cleaned = cleaned(app, c);
    let p = ui.painter().clone();
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    heading(&p, t, c, cards.len(), head);
    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 6.0), rect.max);
    p.rect_filled(body, CornerRadius::same(12), column_fill(t));
    if cards.is_empty() && cleaned.is_empty() {
        let at = pos2(body.center().x, body.min.y + 34.0);
        parts::text(&p, at, Align2::CENTER_CENTER, empty_note(app, c), W::Medium, 12.0, t.muted);
        return (None, None, None);
    }
    let mut out = (None, None);
    let view = ui
        .scope_builder(UiBuilder::new().max_rect(body.shrink(8.0)), |ui| {
            let area = ScrollArea::vertical().id_salt(("col", c.key())).auto_shrink([false, false]);
            let o = scrolled(area, to).show(ui, |ui| {
                out = card_list(ui, t, app, &cards);
                cleaned_box(ui, t, &cleaned);
            });
            view_of(&o)
        })
        .inner;
    (out.0, out.1, Some(view))
}

fn scrolled(area: ScrollArea, to: Option<f32>) -> ScrollArea {
    match to {
        Some(y) => area.vertical_scroll_offset(y),
        None => area,
    }
}

fn view_of<R>(o: &eframe::egui::scroll_area::ScrollAreaOutput<R>) -> View {
    (o.state.clamped_offset().y, o.inner_rect.height(), o.content_size.y)
}

/// All four columns one under the other in one scroll area, each as tall as its cards.
fn stacked(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect, to: Option<f32>) -> (Option<u64>, Option<u64>, View) {
    let mut out = (None, None);
    let view = ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        let area = ScrollArea::vertical().id_salt(STACKED).auto_shrink([false, false]);
        let o = scrolled(area, to).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            for c in Column::ALL {
                let (head, _) = ui.allocate_exact_size(vec2(w, HEAD_H), Sense::hover());
                if c == Column::Done && app.graph_on() {
                    graph_heading(ui, t, app, head);
                    switch(ui, t, app, head);
                    ui.add_space(6.0);
                    let (body, _) = ui.allocate_exact_size(vec2(w, GRAPH_H), Sense::hover());
                    let (c1, o1) = graph::show(ui, t, app, body, column_fill(t));
                    out = (out.0.or(c1), out.1.or(o1));
                    continue;
                }
                heading(ui.painter(), t, c, app.column(c).len(), head);
                if c == Column::Done {
                    switch(ui, t, app, head);
                }
                let cards = app.column(c);
                let cleaned = cleaned(app, c);
                ui.add_space(6.0);
                let bg = ui.painter().add(eframe::egui::Shape::Noop);
                let top = ui.cursor().min.y;
                if cards.is_empty() && cleaned.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
                    parts::text(
                        ui.painter(),
                        r.center(),
                        Align2::CENTER_CENTER,
                        empty_note(app, c),
                        W::Medium,
                        12.0,
                        t.muted,
                    );
                } else {
                    let inner = Rect::from_min_size(pos2(rect.min.x + 8.0, top + 8.0), vec2(w - 16.0, f32::INFINITY));
                    let (c1, o1) = ui
                        .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                            let out = card_list(ui, t, app, &cards);
                            cleaned_box(ui, t, &cleaned);
                            out
                        })
                        .inner;
                    out = (out.0.or(c1), out.1.or(o1));
                    ui.add_space(8.0);
                }
                let body = Rect::from_min_max(pos2(rect.min.x, top), pos2(rect.min.x + w, ui.cursor().min.y));
                ui.painter().set(bg, eframe::egui::Shape::rect_filled(body, 12, column_fill(t)));
                ui.add_space(GAP + 4.0);
            }
        });
        view_of(&o)
    });
    (out.0, out.1, view.inner)
}

fn column_fill(t: &Theme) -> eframe::egui::Color32 {
    t.surface.gamma_multiply(if t.dark { 0.55 } else { 0.7 })
}

fn empty_note(app: &App, c: Column) -> &'static str {
    match c {
        _ if app.hits().is_some() => "No match",
        Column::Working => "Nothing runs",
        Column::NeedsYou => "Nothing needs you",
        Column::Done => "Finished tasks land here",
    }
}

/// The column name and its card count.
fn heading(p: &eframe::egui::Painter, t: &Theme, c: Column, n: usize, head: Rect) {
    let hot = c == Column::NeedsYou && n > 0;
    let hc = if hot { t.readable(t.gold, t.base) } else { t.subtle };
    let lr =
        parts::text(p, pos2(head.min.x + 2.0, head.center().y), Align2::LEFT_CENTER, c.label(), W::SemiBold, 13.0, hc);
    if n > 0 {
        let at = pos2(lr.max.x + 8.0, head.center().y);
        if hot {
            parts::tag(p, t, at, &n.to_string(), t.gold);
        } else {
            parts::text(p, at, Align2::LEFT_CENTER, &n.to_string(), W::Medium, 12.0, t.muted);
        }
    }
}

/// The cards of one column. Returns a clicked and a double-clicked card.
fn card_list(ui: &mut Ui, t: &Theme, app: &App, cards: &[&Task]) -> (Option<u64>, Option<u64>) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let now = format::now();
    let at = At { now };
    let several = app.accounts.len() > 1;
    let words = app.search.as_ref().map(|f| crate::search::words(&f.query)).unwrap_or_default();
    let (mut clicked, mut opened) = (None, None);
    for task in cards {
        let selected = app.selected == Some(task.id);
        let login = several.then(|| app.account_of(task).shown());
        let issue = app.open_issue(task);
        let found = app.hits().and_then(|h| h.get(&task.id)).map(|h| (h, words.as_slice()));
        let r = card(ui, t, task, selected, app.working(task.id), &at, login, issue, found);
        if selected && app.scroll_to_selected {
            r.scroll_to_me(None);
        }
        if r.double_clicked() {
            opened = Some(task.id);
        } else if r.clicked() {
            clicked = Some(task.id);
        }
    }
    (clicked, opened)
}

fn context_label(task: &Task) -> String {
    match task.context_share() {
        Some(share) => format!("{}%", (share * 100.0).round() as u32),
        None => format::tokens(task.context),
    }
}

/// A small ring that fills with Claude's context, and its percent. Only the token count while
/// the window is not known. Returns where it starts.
fn context(p: &eframe::egui::Painter, t: &Theme, task: &Task, right_center: eframe::egui::Pos2) -> f32 {
    let label = context_label(task);
    let Some(share) = task.context_share() else {
        return parts::text(p, right_center, Align2::RIGHT_CENTER, &label, W::MonoMedium, 11.0, t.muted).min.x;
    };
    let c = if share >= 0.5 { super::context_color(t, share) } else { t.muted };
    let pr = parts::text(p, right_center, Align2::RIGHT_CENTER, &label, W::MonoMedium, 11.0, c);
    let center = pos2(pr.min.x - 9.0, right_center.y);
    p.circle_stroke(center, 4.5, (1.5, t.hl_med));
    let turn = share.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let steps = ((turn / 0.2).ceil() as usize).max(1);
    let arc: Vec<_> = (0..=steps)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + turn * i as f32 / steps as f32;
            center + vec2(a.cos(), a.sin()) * 4.5
        })
        .collect();
    p.add(eframe::egui::Shape::line(arc, Stroke::new(1.5, c)));
    center.x - 5.0
}

/// The cards cleanup deleted in the last day. Only the Done column lists them.
fn cleaned(app: &App, c: Column) -> Vec<(String, i64)> {
    if c != Column::Done || app.hits().is_some() {
        return Vec::new();
    }
    app.board.recently_cleaned(format::now()).map(|x| (x.title.clone(), x.at)).collect()
}

/// Rows the box lists before it sums up the rest.
const CLEANED_ROWS: usize = 5;

/// One quiet box under the Done cards: what cleanup deleted, so no popup has to say it.
fn cleaned_box(ui: &mut Ui, t: &Theme, cleaned: &[(String, i64)]) {
    if cleaned.is_empty() {
        return;
    }
    let now = format::now();
    let w = ui.available_width();
    let rows = cleaned.len().min(CLEANED_ROWS);
    let more = cleaned.len() - rows;
    let h = PAD + 14.0 + rows as f32 * 20.0 + if more > 0 { 20.0 } else { 0.0 } + PAD - 4.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    let fill = column_fill(t).lerp_to_gamma(t.base, 0.5);
    p.rect_filled(r, CornerRadius::same(10), fill);
    let x = r.min.x + PAD;
    let right = r.max.x - PAD;
    let mut y = r.min.y + PAD + 7.0;
    parts::text(p, pos2(x, y), Align2::LEFT_CENTER, "Cleaned up", W::SemiBold, 11.0, t.subtle);
    for (title, at) in &cleaned[..rows] {
        y += 20.0;
        let age = format::ago(*at, now);
        let ar = parts::text(p, pos2(right, y), Align2::RIGHT_CENTER, &age, W::Medium, 11.0, t.muted);
        let title = parts::wrapped(p, title, W::Medium, 12.0, t.muted, ar.min.x - 10.0 - x, 1);
        p.galley(pos2(x, y - title.size().y / 2.0), title, t.muted);
    }
    if more > 0 {
        y += 20.0;
        parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &format!("and {more} more"), W::Medium, 12.0, t.muted);
    }
}

/// What every card on the board shares: the time now.
struct At {
    now: i64,
}

/// `login`: the task's login name, shown when there is more than one. `issue`: why its issue is still open.
/// `found`: the search hit and its words. The card marks them and shows where they are in place of the status.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    t: &Theme,
    task: &Task,
    selected: bool,
    running: bool,
    at: &At,
    login: Option<&str>,
    issue: Option<&Issue>,
    found: Option<(&Hit, &[String])>,
) -> eframe::egui::Response {
    let now = at.now;
    let w = ui.available_width();
    let p = ui.painter().clone();
    let text_w = w - PAD * 2.0;
    let title = match found {
        Some((_, words)) => search::marked(&p, t, &task.title, words, W::SemiBold, 14.0, t.text, text_w, 2),
        None => parts::wrapped(&p, &task.title, W::SemiBold, 14.0, t.text, text_w, 2),
    };
    let color = match issue {
        _ if task.archived => t.muted,
        Some(i) if i.state == State::Failed => t.love,
        Some(_) => t.gold,
        None => state_color(t, task),
    };
    let (status, sc) = match task.column {
        _ if let Some(i) = issue => (i.note.clone(), t.readable(color, t.surface)),
        _ if !task.started() => ("Not started. s sends it".to_string(), t.muted),
        Column::Working => (task.status.clone(), t.subtle),
        _ => (task.status.clone(), t.readable(color, t.surface)),
    };
    let dot = task.started();
    let sw = if dot { text_w - 14.0 } else { text_w };
    let status = match found.filter(|(h, _)| !h.snippet.is_empty()) {
        Some((h, words)) => {
            let line = format!("{}{}", search::label(h.place), h.snippet);
            search::marked(&p, t, &line, words, W::Medium, 12.0, t.subtle, sw, 2)
        }
        None => parts::wrapped(&p, &status, W::Medium, 12.0, sc, sw, 2),
    };
    // In the search field y, a and d are text.
    let ask = selected && task.ask.is_some() && !ui.memory(|m| m.has_focus(search::field_id()));
    let h = PAD + 14.0 + 8.0 + title.size().y + 6.0 + status.size().y + if ask { 30.0 } else { 0.0 } + PAD;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::CLICK);
    // The highlight fades between cards instead of jumping.
    let on = crate::theme::motion::toggle(ui.ctx(), eframe::egui::Id::unique(("card-on", task.id)), selected);
    // No border: the selected card shows by its fill.
    let fill = t.surface.lerp_to_gamma(t.iris, 0.16 * on);
    p.rect_filled(r, CornerRadius::same(10), fill);
    let x = r.min.x + PAD;
    let mut y = r.min.y + PAD;
    let mut right = r.max.x - PAD;
    let age = format::ago(task.updated, now);
    let ar = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, &age, W::Medium, 11.0, t.muted);
    right = ar.min.x - 8.0;
    let mut tags: Vec<(String, eframe::egui::Color32)> = Vec::new();
    if task.archived {
        tags.push(("archived".into(), t.subtle));
    } else if task.column == Column::NeedsYou
        && matches!(task.need, Need::Ready | Need::Unmerged | Need::Unreleased | Need::Review)
    {
        tags.push((task.need.label().to_lowercase(), color));
    }
    if task.cleanup {
        tags.push(("cleanup".into(), t.subtle));
    }
    let agents = task.running_agents();
    if agents > 0 {
        tags.push((if agents == 1 { "1 agent".into() } else { format!("{agents} agents") }, t.iris));
    }
    if task.need == Need::Failed || issue.is_some_and(|i| i.state == State::Failed) {
        tags.push(("failed".into(), t.love));
    } else if issue.is_some() {
        tags.push(("issue open".into(), t.gold));
    }
    // A narrow card has no room for every label. The state and the ticket stay, the login goes first.
    let width = |s: &str, w: W| parts::text_size(&p, s, w, 11.0).x + 8.0;
    let mut free = right - x - tags.iter().map(|(s, _)| width(s, W::SemiBold)).sum::<f32>();
    if !task.ticket.is_empty() {
        free -= width(&task.ticket, W::MonoMedium);
    }
    let mut fits = |w: f32| {
        let ok = w <= free;
        if ok {
            free -= w;
        }
        ok
    };
    let preview = !task.previews.is_empty() && fits(width("preview", W::SemiBold));
    let show_context = task.context > 0 && fits(width(&context_label(task), W::MonoMedium) + 14.0);
    let login = login.filter(|name| fits(width(name, W::MonoMedium)));
    if show_context {
        right = context(&p, t, task, pos2(right, y + 7.0)) - 8.0;
    }
    if preview {
        let c = t.readable(t.iris, fill);
        let pr = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, "preview", W::SemiBold, 11.0, c);
        right = pr.min.x - 8.0;
    }
    if let Some(name) = login {
        let lr = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, name, W::MonoMedium, 11.0, t.subtle);
        right = lr.min.x - 8.0;
    }
    for (label, c) in &tags {
        let c = t.readable(*c, fill);
        let tr = parts::text(&p, pos2(right, y + 7.0), Align2::RIGHT_CENTER, label, W::SemiBold, 11.0, c);
        right = tr.min.x - 8.0;
    }
    // The ticket id Claude found for the task, like KAA-50. Only a hint: it may live in any tracker.
    let mut left = x;
    if !task.ticket.is_empty() {
        let c = t.readable(t.foam, fill);
        let g = parts::cut(&p, &task.ticket, W::MonoMedium, 11.0, c, (right - left).max(0.0));
        p.galley(pos2(left, y + 7.0 - g.size().y / 2.0), g.clone(), c);
        left += g.size().x + 10.0;
    }
    // Only the worktree names. They get the space the labels on the right leave and are cut with "…".
    if !task.worktrees.is_empty() && left < right - 30.0 {
        parts::folder(&p, pos2(left + 6.0, y + 7.0), 12.0, t.muted);
        let names: Vec<String> = task.worktrees.iter().map(|w| format::folder_name(std::path::Path::new(w))).collect();
        let g = parts::cut(&p, &names.join("  \u{00b7}  "), W::MonoMedium, 11.0, t.muted, right - left - 17.0);
        p.galley(pos2(left + 17.0, y + 7.0 - g.size().y / 2.0), g, t.muted);
    }
    y += 14.0 + 8.0;
    p.galley(pos2(x, y), title.clone(), t.text);
    y += title.size().y + 6.0;
    let sx = if dot {
        p.circle_filled(pos2(x + 4.0, y + 8.0), 3.5, color);
        if running {
            working(&p, ui.input(|i| i.time) as f32, pos2(x + 4.0, y + 8.0), r, color);
        }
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

/// Shows that Claude works on this card: a ring pings out of the status dot and a short bar
/// slides along the card's bottom edge.
pub fn working(p: &eframe::egui::Painter, time: f32, dot: eframe::egui::Pos2, card: Rect, c: eframe::egui::Color32) {
    let ping = (time * 0.8).fract();
    p.circle_stroke(dot, 3.5 + 7.0 * ping, Stroke::new(1.5, c.gamma_multiply(0.7 * (1.0 - ping))));
    if card.width() < 40.0 {
        return;
    }
    let edge = card.shrink2(vec2(12.0, 0.0));
    let span = edge.width() * 0.3;
    let x = edge.min.x - span + (edge.width() + span) * (time * 0.4).fract();
    let (a, b) = (x.max(edge.min.x), (x + span).min(edge.max.x));
    if b > a {
        let bar = Rect::from_min_max(pos2(a, card.max.y - 3.0), pos2(b, card.max.y - 1.0));
        p.rect_filled(bar, 1, c.gamma_multiply(0.75));
    }
}
