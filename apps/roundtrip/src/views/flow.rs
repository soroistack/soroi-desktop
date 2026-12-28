//! A flow as a picture: a line for each part that takes part, and an arrow for each thing that is said.

use eframe::egui::{
    Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, Ui, pos2, vec2,
};

use super::request::{go_button, server_button};
use super::{BAR_H, at, method_color, para, row_fill, status_color};
use crate::app::{Act, App};
use crate::format::{duration, reason};
use crate::model::{Endpoint, Flow, Step};
use crate::run::Input;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

/// The row with the names of the lanes. It stays at the top while the picture scrolls.
const NAMES: f32 = 34.0;
const HEAD: f32 = 34.0;
const ARROW: f32 = 36.0;
const PAD: f32 = 10.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(f) = app.flow() else { return };
    let area = ui.max_rect();
    let bar = Rect::from_min_size(area.min, vec2(area.width(), BAR_H)).shrink2(vec2(16.0, 10.0));
    top(ui, t, app, &f, bar);
    let body = Rect::from_min_max(pos2(area.min.x, area.min.y + BAR_H), area.max);
    at(ui, body, "flow-body", |ui| {
        ui.set_clip_rect(body);
        ScrollArea::vertical().id_salt(("flow", &f.id)).auto_shrink([false, false]).show(ui, |ui| {
            let r = ui.available_rect_before_wrap();
            let inner = Rect::from_min_max(pos2(r.min.x + 24.0, r.min.y), pos2(r.max.x - 24.0, r.max.y));
            let used = at(ui, inner, "flow-page", |ui| {
                ui.add_space(12.0);
                para(ui, &f.name, W::Bold, 20.0, t.text, 3);
                if !f.about.is_empty() {
                    ui.add_space(6.0);
                    para(ui, &f.about, W::Medium, 13.5, t.subtle.lerp_to_gamma(t.text, 0.3), 30);
                }
                ui.add_space(18.0);
                picture(ui, t, app, &f);
                ui.min_rect()
            });
            ui.allocate_rect(used, Sense::hover());
            ui.add_space(24.0);
        });
    });
}

fn top(ui: &mut Ui, t: &Theme, app: &mut App, f: &Flow, r: Rect) {
    let go = Rect::from_min_max(pos2(r.max.x - 86.0, r.min.y), r.max);
    let bar = Rect::from_min_max(r.min, pos2(go.min.x - 8.0, r.max.y));
    let p = ui.painter().clone();
    p.rect_filled(bar, CornerRadius::same(10), t.hl_low.lerp_to_gamma(t.hl_med, 0.35));
    let y = bar.center().y;
    let s = server_button(ui, t, app, bar.min.x + 8.0, y, bar.width() * 0.6);
    let runs = app.running.as_ref().filter(|x| x.act == Act::Flow);
    let done = app.flows.get(&f.id);
    let passed = done.map_or(0, |l| l.iter().flatten().filter(|s| s.passed()).count());
    let n = f.steps.len();
    let (text, c) = match (runs, done) {
        (Some(r), _) => (format!("Step {} of {n}", r.step + 1), t.subtle),
        (None, Some(_)) if passed == n => ("Every step went well".to_string(), t.readable(t.foam, t.hl_low)),
        (None, Some(l)) if l.iter().flatten().any(|s| !s.passed()) => {
            (format!("Stopped at {}", title(app, &f.steps[passed])), t.readable(t.love, t.hl_low))
        }
        _ => (crate::format::count(n, "step"), t.subtle),
    };
    let x = s.max.x + 12.0;
    parts::cut(&p, pos2(x, y), &text, W::Medium, 13.0, c, bar.max.x - x - 12.0);
    go_button(ui, t, app, go, "Run", Act::Flow);
}

/// What a step is called: its note, or the name of its endpoint.
fn title<'a>(app: &'a App, s: &'a Step) -> &'a str {
    let e = app.project.as_ref().and_then(|p| p.api.endpoint(&s.call));
    if s.note.is_empty() { e.map_or(s.call.as_str(), Endpoint::title) } else { &s.note }
}

/// Everybody who takes part: the person, the API, then the others in the order they come up.
fn lanes(f: &Flow) -> Vec<&str> {
    let mut all = vec!["You", "API"];
    for h in f.steps.iter().flat_map(|s| &s.inside) {
        if !all.contains(&h.to.as_str()) {
            all.push(&h.to);
        }
    }
    all
}

fn height(s: &Step) -> f32 {
    PAD + HEAD + ARROW * (2 + s.inside.len()) as f32 + PAD
}

fn picture(ui: &mut Ui, t: &Theme, app: &mut App, f: &Flow) {
    let lanes = lanes(f);
    let w = ui.available_width();
    let (first, last) = (46.0, w - 44.0);
    let gap = (last - first) / (lanes.len() - 1) as f32;
    let total = NAMES + f.steps.iter().map(height).sum::<f32>();
    let (all, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
    let xs: Vec<f32> = (0..lanes.len()).map(|i| all.min.x + first + gap * i as f32).collect();
    let p = ui.painter().clone();
    // The rows go under the lines, so the lines are not cut by a selected row.
    let mut y = all.min.y + NAMES;
    let mut rows = Vec::new();
    for (i, s) in f.steps.iter().enumerate() {
        let r = Rect::from_min_size(pos2(all.min.x - 10.0, y), vec2(w + 20.0, height(s)));
        let resp = ui.interact(r, Id::unique(("step", &f.id, i)), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let fill = row_fill(ui, t, r, &resp, app.step == i);
        if resp.clicked() {
            app.step = i;
        }
        if app.step == i && app.reveal {
            ui.scroll_to_rect(Rect::from_min_max(r.min - vec2(0.0, NAMES), r.max), None);
        }
        // Words sit on the lines, so they get the color of the row behind them.
        rows.push((r, t.base.blend(fill)));
        y = r.max.y;
    }
    app.reveal = false;
    let line = Stroke::new(1.0, t.hl_high);
    for x in &xs {
        p.vline(*x, all.min.y + 28.0..=all.max.y, line);
    }
    for (i, s) in f.steps.iter().enumerate() {
        step(ui, &p, t, app, f, i, s, rows[i].0.shrink2(vec2(10.0, 0.0)), rows[i].1, &xs, &lanes);
    }
    let top = all.min.y.max(ui.clip_rect().min.y);
    if top > all.min.y {
        let behind = Rect::from_min_max(pos2(all.min.x - 10.0, top), pos2(all.max.x + 10.0, top + 28.0));
        p.rect_filled(behind, CornerRadius::ZERO, t.base);
    }
    for (i, (x, name)) in xs.iter().zip(&lanes).enumerate() {
        let room = if i == 0 { 88.0 } else { gap - 10.0 };
        let g = crate::theme::layout::cut(&p, name, W::SemiBold, 12.0, t.subtle, room.max(24.0));
        let left = (x - g.size().x / 2.0).min(all.max.x - g.size().x);
        p.galley(pos2(left, top + 6.0), g, t.subtle);
    }
}

struct Arrow {
    from: f32,
    to: f32,
    y: f32,
}

#[allow(clippy::too_many_arguments)]
fn step(
    ui: &Ui,
    p: &Painter,
    t: &Theme,
    app: &App,
    f: &Flow,
    i: usize,
    s: &Step,
    r: Rect,
    bg: Color32,
    xs: &[f32],
    lanes: &[&str],
) {
    let Some(project) = &app.project else { return };
    let e = project.api.endpoint(&s.call);
    let shown = app.flows.get(&f.id).and_then(|l| l.get(i)).and_then(Option::as_ref);
    let runs = app.running.as_ref().is_some_and(|x| x.act == Act::Flow && x.step == i);
    let say = |at: Pos2, text: &str, w: W, size: f32, c: Color32| -> f32 {
        let g = crate::theme::layout::cut(p, text, w, size, c, r.max.x - at.x);
        let b = Rect::from_min_size(pos2(at.x, at.y - g.size().y / 2.0), g.size());
        p.rect_filled(b.expand2(vec2(4.0, 0.0)), CornerRadius::ZERO, bg);
        p.galley(b.min, g, c);
        b.max.x
    };
    let (you, api) = (xs[0], xs[1]);
    let head = r.min.y + PAD + HEAD / 2.0;
    let n = pos2(r.min.x + 10.0, head);
    let state = match shown {
        Some(s) if s.passed() => Some(t.foam),
        Some(_) => Some(t.love),
        None => None,
    };
    match (state, shown) {
        (Some(c), Some(s)) => {
            p.circle_filled(n, 9.0, c);
            parts::icon(p, n, if s.passed() { Icon::Check } else { Icon::X }, 12.0, t.on_accent(c));
        }
        _ => {
            p.circle_filled(n, 4.0, if runs { t.iris } else { t.muted });
        }
    }
    say(pos2(r.min.x + 28.0, head), title(app, s), W::SemiBold, 13.5, t.text);

    let mut arrows = Vec::new();
    let mut y = r.min.y + PAD + HEAD;
    let mut next = || {
        y += ARROW;
        y - 10.0
    };
    let (method, path) = s.call.split_once(' ').unwrap_or(("", &s.call));
    let line = next();
    let c = method_color(t, method, bg);
    let x = say(pos2(you + 10.0, line - 12.0), method, W::MonoMedium, 11.5, c);
    let x = say(pos2(x + 7.0, line - 12.0), path, W::Mono, 12.0, t.text);
    let secret = |n: &String| project.api.values.iter().any(|v| v.name == *n && v.secret);
    let mut uses = e.map(|e| Input::step(e, s).uses(&project.api)).unwrap_or_default();
    uses.retain(|n| !secret(n));
    if !uses.is_empty() && x + 40.0 < r.max.x {
        say(pos2(x + 10.0, line - 12.0), &format!("with {}", uses.join(", ")), W::Medium, 12.0, t.subtle);
    }
    arrows.push(Arrow { from: you, to: api, y: line });
    for h in &s.inside {
        let line = next();
        let to = lanes.iter().position(|l| *l == h.to).map_or(api, |i| xs[i]);
        say(pos2(api + 10.0, line - 12.0), &h.does, W::Medium, 12.0, t.subtle.lerp_to_gamma(t.text, 0.3));
        arrows.push(Arrow { from: api, to, y: line });
    }
    let line = next();
    let (text, c) = match shown.map(|s| (s.status(), s)) {
        Some((Some(got), a)) => {
            let ms = a.result.as_ref().map_or(0, |r| r.1.ms);
            let text = match a.expect.filter(|e| *e != got) {
                Some(want) => format!("{got}, expected {want}"),
                None => format!("{got} {}  {}", reason(got), duration(ms)),
            };
            (text, status_color(t, got, bg))
        }
        Some((None, _)) => ("No answer".to_string(), t.readable(t.love, bg)),
        None => (s.expect.map_or("Answer".to_string(), |e| e.to_string()), t.muted),
    };
    let x = say(pos2(you + 10.0, line - 12.0), &text, W::MonoMedium, 11.5, c);
    let mut keeps: Vec<&String> = s.save.keys().chain(e.into_iter().flat_map(|e| e.save.keys())).collect();
    keeps.dedup();
    if !keeps.is_empty() && x + 40.0 < r.max.x && shown.is_none_or(|s| s.passed()) {
        let names: Vec<&str> = keeps.iter().map(|k| k.as_str()).collect();
        let c = t.readable(t.iris, bg);
        say(pos2(x + 10.0, line - 12.0), &format!("keeps {}", names.join(", ")), W::Medium, 12.0, c);
    }
    arrows.push(Arrow { from: api, to: you, y: line });

    let last = arrows.len() - 1;
    for (k, a) in arrows.iter().enumerate() {
        let c = match (k == last, shown, runs) {
            (true, Some(_), _) => c,
            (_, _, true) | (_, Some(_), _) => t.subtle,
            _ => t.muted,
        };
        arrow(p, a, c, k == last);
    }
    if runs {
        // A dot walks along the arrows while the call is on its way.
        let time = ui.input(|i| i.time) as f32 * 2.2;
        let at = time % arrows.len() as f32;
        let a = &arrows[at as usize];
        p.circle_filled(pos2(a.from + (a.to - a.from) * at.fract(), a.y), 4.0, t.iris);
        ui.ctx().request_repaint();
    }
}

fn arrow(p: &Painter, a: &Arrow, c: Color32, dashed: bool) {
    let d = (a.to - a.from).signum();
    let (from, to) = (pos2(a.from + 4.0 * d, a.y), pos2(a.to - 4.0 * d, a.y));
    let st = Stroke::new(1.5, c);
    if dashed {
        p.extend(Shape::dashed_line(&[from, to], st, 5.0, 4.0));
    } else {
        p.line_segment([from, to], st);
    }
    let tip = |dy: f32| pos2(to.x - 5.5 * d, to.y + dy);
    p.add(Shape::line(vec![tip(-4.0), to, tip(4.0)], st));
}
