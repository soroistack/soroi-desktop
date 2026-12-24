use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, Ui,
    epaint::CubicBezierShape, pos2, style::ScrollAnimation, vec2,
};

use super::sidebar::{entry, stash_name};
use super::{lane_color, row_fill};
use crate::app::{App, Label, LabelKind, Repo, Sel};
use crate::ask::PickFor;
use crate::format;
use crate::graph::Edge;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const ROW_H: f32 = 30.0;
const LEFT: f32 = 22.0;
/// The widest the lanes get. With more lanes they move closer together.
const LANES_W: f32 = 200.0;

pub enum Do {
    Select(Sel),
    Files,
    Checkout(String),
    Detach(String),
    Branch(String),
    Pick(String),
    Merge(String),
    Rebase(PickFor, String),
    Copy(String),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let area = ui.max_rect();
    let Some(r) = &app.repo else { return };
    if r.rows() == 0 {
        let line = if r.done { "No commits yet" } else { "Reading the history" };
        parts::text(ui.painter(), area.center(), Align2::CENTER_CENTER, line, W::Medium, 13.0, t.muted);
        return;
    }
    let lanes = r.graph.width.max(1) as f32;
    let step = (LANES_W / lanes).clamp(5.0, 17.0);
    let graph_w = LEFT + (lanes * step).min(LANES_W) + 8.0;
    let selected = app.sel.as_ref().and_then(|s| r.row_of(s));
    let reveal = std::mem::take(&mut app.reveal);
    let now = format::now();
    let (mut todo, mut last_row) = (None, 0);
    ScrollArea::vertical().id_salt("graph").auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        let Some(r) = &app.repo else { return };
        let n = r.rows();
        ui.set_height(n as f32 * ROW_H + 8.0);
        let top = ui.max_rect().min;
        let width = ui.max_rect().width();
        let row_rect = |i: usize| Rect::from_min_size(pos2(top.x, top.y + i as f32 * ROW_H), vec2(width, ROW_H));
        if let Some(i) = selected.filter(|_| reveal) {
            // Two more rows, so the next ones to go to are in view too.
            let area = row_rect(i).expand2(vec2(0.0, 2.0 * ROW_H));
            ui.scroll_to_rect_animation(area, None, ScrollAnimation::none());
        }
        let first = (view.min.y / ROW_H).floor().max(0.0) as usize;
        let last = ((view.max.y / ROW_H).ceil().max(0.0) as usize).min(n);
        last_row = last;
        let dot = |i: usize, lane: u16| pos2(top.x + LEFT + lane as f32 * step, row_rect(i).center().y);

        let resps: Vec<_> = (first..last)
            .map(|i| {
                let resp = ui.interact(row_rect(i), ui.scope_id().with(("row", i)), Sense::click());
                row_fill(ui, t, row_rect(i).shrink2(vec2(6.0, 0.5)), &resp, selected == Some(i));
                resp.on_hover_cursor(CursorIcon::PointingHand)
            })
            .collect();
        // With very many lanes the last ones are cut off, not drawn over the text.
        let clip = Rect::from_min_max(pos2(top.x, area.min.y), pos2(top.x + graph_w, area.max.y));
        let graph = ui.painter().with_clip_rect(clip);
        // The lines of the row above the first one reach into view.
        for i in first.saturating_sub(1)..last {
            for e in &r.graph.rows[i].edges {
                line(&graph, t, dot(i, e.from), dot(i + 1, e.to), e);
            }
        }
        for (i, resp) in (first..last).zip(resps) {
            let faded = app.search.on() && !i.checked_sub(r.wip as usize).is_some_and(|c| app.search.is_hit(c));
            let g = &r.graph.rows[i];
            let color = lane_color(t, g.color);
            let rect = row_rect(i);
            let text = Rect::from_min_max(pos2(rect.min.x + graph_w, rect.min.y), pos2(rect.max.x - 18.0, rect.max.y));
            match r.commit_at(i) {
                None => wip_row(ui, t, r, dot(i, 0), text),
                Some(c) => {
                    let labels = r.labels.get(&c.sha).map_or(&[][..], Vec::as_slice);
                    paint_dot(&graph, t, dot(i, g.lane), color, labels, c.parents.len() > 1);
                    let alpha = if faded { 0.32 } else { 1.0 };
                    commit_row(ui, t, text, c, labels, color, now, alpha);
                }
            }
            let sel = r.commit_at(i).map_or(Sel::Wip, |c| Sel::Commit(c.sha.clone()));
            if resp.double_clicked() {
                todo = Some(Do::Files);
            } else if resp.clicked() || resp.secondary_clicked() {
                todo = Some(Do::Select(sel));
            }
            if let Some(c) = r.commit_at(i) {
                resp.context_menu(|ui| menu(ui, r, &c.sha, &mut todo));
            }
        }
    });
    app.near_end(last_row);
    if let Some(d) = todo {
        run(ui, app, d);
    }
}

pub fn run(ui: &Ui, app: &mut App, what: Do) {
    match what {
        Do::Select(s) => app.select(s),
        Do::Files => app.move_file(0),
        Do::Checkout(b) => app.ask_checkout(&b),
        Do::Detach(sha) => app.ask_detach(&sha),
        Do::Branch(sha) => app.ask_branch(&sha),
        Do::Pick(sha) => app.ask_cherry_pick(&sha),
        Do::Merge(b) => app.ask_merge(&b),
        Do::Rebase(what, b) => app.picked(what, &b),
        Do::Copy(sha) => {
            app.toast(true, &format!("Copied {}", &sha[..7]), "");
            ui.ctx().copy_text(sha);
        }
    }
}

/// What a commit can do: on a right click in the graph, and on the button next to its message.
pub fn menu(ui: &mut Ui, r: &Repo, sha: &str, todo: &mut Option<Do>) {
    let labels = r.labels.get(sha).map_or(&[][..], Vec::as_slice);
    let branches = labels.iter().filter(|l| matches!(l.kind, LabelKind::Local | LabelKind::Remote));
    let on = r.state.branch.as_deref();
    for l in branches {
        if entry(ui, &format!("Check out {}", l.name)) {
            *todo = Some(Do::Checkout(l.name.clone()));
        }
        if let Some(on) = on {
            if entry(ui, &format!("Merge {} into {on}\u{2026}", l.name)) {
                *todo = Some(Do::Merge(l.name.clone()));
            }
            if entry(ui, &format!("Rebase {on} onto {}\u{2026}", l.name)) {
                *todo = Some(Do::Rebase(PickFor::Rebase, l.name.clone()));
            }
        }
        ui.separator();
    }
    if labels.iter().all(|l| l.kind != LabelKind::Stash) {
        if entry(ui, "New branch here\u{2026}") {
            *todo = Some(Do::Branch(sha.into()));
        }
        if let Some(on) = on.filter(|_| r.state.head.as_deref() != Some(sha))
            && entry(ui, &format!("Cherry-pick onto {on}\u{2026}"))
        {
            *todo = Some(Do::Pick(sha.into()));
        }
        if entry(ui, "Check out this commit\u{2026}") {
            *todo = Some(Do::Detach(sha.into()));
        }
    }
    if entry(ui, "Copy the hash") {
        *todo = Some(Do::Copy(sha.into()));
    }
}

fn line(p: &Painter, t: &Theme, a: Pos2, b: Pos2, e: &Edge) {
    let stroke = Stroke::new(2.0, lane_color(t, e.color));
    if e.dashed {
        p.extend(Shape::dashed_line(&[a, b], Stroke::new(1.6, t.muted), 3.5, 3.5));
    } else if e.from == e.to {
        p.line_segment([a, b], stroke);
    } else {
        let h = (b.y - a.y) * 0.62;
        let pts = [a, a + vec2(0.0, h), b - vec2(0.0, h), b];
        p.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, stroke));
    }
}

/// A round dot per commit: smaller for a merge, a ring for the checked-out commit, a square for a stash.
fn paint_dot(p: &Painter, t: &Theme, at: Pos2, c: Color32, labels: &[Label], merge: bool) {
    let has = |k: LabelKind| labels.iter().any(|l| l.kind == k);
    if has(LabelKind::Stash) {
        let r = Rect::from_center_size(at, vec2(10.0, 10.0));
        p.rect_filled(r.expand(1.5), CornerRadius::same(4), t.base);
        p.rect_stroke(r.shrink(0.5), CornerRadius::same(3), Stroke::new(2.0, c), eframe::egui::StrokeKind::Middle);
    } else if has(LabelKind::Head) {
        p.circle_filled(at, 8.0, t.base);
        p.circle_stroke(at, 6.0, Stroke::new(2.0, c));
        p.circle_filled(at, 3.2, c);
    } else {
        let r = if merge { 3.6 } else { 5.0 };
        p.circle_filled(at, r + 1.8, t.base);
        p.circle_filled(at, r, c);
    }
}

fn wip_row(ui: &Ui, t: &Theme, r: &Repo, dot: Pos2, text: Rect) {
    let p = ui.painter();
    p.circle_filled(dot, 7.0, t.base);
    let c = if r.state.pending.is_some() { t.readable(t.gold, t.base) } else { t.subtle };
    p.circle_stroke(dot, 5.0, Stroke::new(1.8, c));
    let y = text.center().y;
    let name = match &r.state.pending {
        Some(p) => format!("{} in progress", crate::actions::name(p)),
        None => "Uncommitted changes".into(),
    };
    let nr = parts::cut(p, pos2(text.min.x, y), &name, W::SemiBold, 13.0, t.text, text.width());
    let n = super::toolbar::files_word(r.state.changes.len());
    if nr.max.x + 80.0 < text.max.x {
        parts::text(p, pos2(nr.max.x + 9.0, y), Align2::LEFT_CENTER, &n, W::Medium, 12.0, t.muted);
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_row(
    ui: &Ui,
    t: &Theme,
    r: Rect,
    c: &crate::repo::Commit,
    labels: &[Label],
    color: Color32,
    now: i64,
    alpha: f32,
) {
    let p = ui.painter();
    let y = r.center().y;
    let when = format::ago(c.time, now);
    let muted = t.muted.gamma_multiply(alpha);
    parts::text(p, pos2(r.max.x, y), Align2::RIGHT_CENTER, &when, W::Medium, 12.0, muted);
    let mut end = r.max.x - 82.0;
    if r.width() > 470.0 {
        let author = pos2(r.max.x - 82.0 - 106.0, y);
        parts::cut(p, author, &c.author, W::Medium, 12.0, muted, 100.0);
        end = author.x - 12.0;
    }
    let mut x = r.min.x;
    // Names keep at least half of the row free for the subject.
    let limit = r.min.x + (end - r.min.x) * 0.55;
    for (i, l) in labels.iter().enumerate() {
        let room = limit - x;
        if room < 60.0 {
            let more = format!("+{}", labels.len() - i);
            x = parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &more, W::SemiBold, 11.0, muted).max.x + 8.0;
            break;
        }
        x = pill(ui, t, pos2(x, y), l, color, room.min(170.0), alpha) + 6.0;
    }
    if !labels.is_empty() {
        x += 2.0;
    }
    let stash = labels.iter().any(|l| l.kind == LabelKind::Stash);
    let subject = if stash { stash_name(&c.subject) } else { &c.subject };
    let ink = if c.parents.len() > 1 { t.subtle } else { t.text };
    parts::cut(p, pos2(x, y), subject, W::Medium, 13.0, ink.gamma_multiply(alpha), end - x);
}

/// A branch, tag or stash name on a tint of its color. Returns its right edge.
fn pill(ui: &Ui, t: &Theme, left: Pos2, l: &Label, lane: Color32, room: f32, alpha: f32) -> f32 {
    let p = ui.painter();
    let (ic, c) = match l.kind {
        LabelKind::Head | LabelKind::Local => (None, lane),
        LabelKind::Remote => (Some(Icon::Cloud), lane),
        LabelKind::Tag => (Some(Icon::Tag), t.subtle),
        LabelKind::Stash => (Some(Icon::Stash), t.subtle),
    };
    let head = l.kind == LabelKind::Head;
    let (fill, ink) = if head { (c, t.on_accent(c)) } else { (Theme::tint(c, 0.17), t.readable(c, t.overlay)) };
    let (fill, ink) = (fill.gamma_multiply(alpha), ink.gamma_multiply(alpha));
    let mut x = left.x + 8.0;
    let bg = p.add(Shape::Noop);
    if let Some(ic) = ic {
        parts::icon(p, pos2(x + 5.0, left.y), ic, 11.0, ink);
        x += 15.0;
    }
    let tail = if l.synced { 17.0 } else { 0.0 };
    let r = parts::cut(p, pos2(x, left.y), &l.name, W::SemiBold, 11.5, ink, room - (x - left.x) - 8.0 - tail);
    let mut end = r.max.x;
    if l.synced {
        parts::icon(p, pos2(end + 11.0, left.y), Icon::Cloud, 11.0, ink.gamma_multiply(0.8));
        end += tail;
    }
    let rect = Rect::from_min_max(pos2(left.x, left.y - 10.0), pos2(end + 8.0, left.y + 10.0));
    p.set(bg, Shape::rect_filled(rect, CornerRadius::same(6), fill));
    rect.max.x
}
