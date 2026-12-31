//! The Done column as a live graph, like the one on kaarel.dev: branches grow upwards while Claude works.

use eframe::egui::{Align2, Color32, CursorIcon, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::color_of;
use crate::app::App;
use crate::graph::{End, EndKind, Ev, EvKind, FADE, Graph, Lane, ROW};
use crate::model::{Column, Need, by_tool};
use crate::theme::parts;
use crate::theme::{Theme, W};

fn ramp(x: f64, dur: f64) -> f32 {
    (x / dur).clamp(0.0, 1.0) as f32
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

/// An S-curve with vertical ends, the shape git graph tools use for forks and merges.
fn curve(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let my = (a.y + b.y) / 2.0;
    (0..=20)
        .map(|i| {
            let k = i as f32 / 20.0;
            let u = 1.0 - k;
            let (p, q, r, s) = (u * u * u, 3.0 * u * u * k, 3.0 * u * k * k, k * k * k);
            pos2((p + q) * a.x + (r + s) * b.x, p * a.y + (q + r) * my + s * b.y)
        })
        .collect()
}

struct Draw<'a> {
    p: Painter,
    t: &'a Theme,
    g: &'a Graph,
    x0: f32,
    top: f32,
    bottom: f32,
    text_x: f32,
    right: f32,
    /// The column's fill, for rings that cover the line under them.
    bg: Color32,
    /// Lanes close together get smaller dots.
    k: f32,
}

impl Draw<'_> {
    fn x(&self, at: f32) -> f32 {
        self.x0 + at * self.g.lane_w
    }

    /// Where the open lane in a slot is now. 0: main.
    fn slot_x(&self, slot: usize) -> f32 {
        let lane = self.g.lanes.iter().find(|l| l.slot == slot && l.end.is_none());
        self.x(lane.map_or(slot as f32, |l| l.at))
    }

    /// A painter for the top of a lane. It fades out when its chat goes quiet.
    fn painter_of(&self, l: &Lane) -> Painter {
        let mut p = self.p.clone();
        if let Some(e) = l.end.as_ref().filter(|e| e.kind == EndKind::Quiet) {
            p.multiply_opacity(1.0 - ramp(self.g.now - e.time, FADE));
        }
        p
    }

    fn y(&self, pos: f64) -> f32 {
        (self.top + ROW + (self.g.pos - pos) as f32).clamp(self.top, self.bottom + 80.0)
    }

    fn tint(&self, lane: &Lane) -> Color32 {
        let t = self.t;
        let all =
            [t.iris, t.foam, t.rose, t.pine, t.iris.lerp_to_gamma(t.rose, 0.5), t.foam.lerp_to_gamma(t.pine, 0.5)];
        t.readable(all[lane.key as usize % all.len()].lerp_to_gamma(t.subtle, 0.2), self.bg)
    }

    fn lane_line(&self, l: &Lane, selected: bool) {
        let tint = self.tint(l);
        let x = self.x(l.at);
        let start = self.y(l.born);
        let mut pts = if start < self.bottom {
            let from = self.slot_x(l.from);
            curve(pos2(from, start + ROW), pos2(x, start))
        } else {
            vec![pos2(x, self.bottom + 10.0)]
        };
        let mut alpha = 0.75;
        let end = l.end.as_ref().filter(|e| e.kind != EndKind::Quiet);
        if let Some(e) = end {
            let y = self.y(e.pos);
            alpha = if e.kind == EndKind::Merged { 0.42 } else { 0.32 };
            if e.kind == EndKind::Merged {
                pts.extend(self.bend(l, e));
            } else {
                pts.push(pos2(x, y));
            }
        } else {
            pts.push(pos2(x, self.top));
        }
        if let Some(e) = end {
            if e.kind == EndKind::Merged {
                self.p.add(Shape::line(pts.clone(), Stroke::new(1.4, tint.gamma_multiply(alpha))));
                let hot = 1.0 - ramp(self.g.now - e.time, 1.3);
                if hot > 0.0 {
                    self.p.add(Shape::line(pts, Stroke::new(1.8, self.t.gold.gamma_multiply(hot * hot * 0.8))));
                }
            } else {
                self.p.extend(Shape::dashed_line(&pts, Stroke::new(1.4, tint.gamma_multiply(alpha)), 3.0, 4.0));
            }
            return;
        }
        // A quiet lane stops at its last row.
        let top = l.end.as_ref().map_or(self.top, |e| self.y(e.pos));
        let glow = if selected { 0.3 } else { 0.0 };
        // The fork's curve, then one straight piece per state.
        let bend = pts.len() - 1;
        let color = |c: Column, n: Need| match c {
            Column::Working => (tint, 0.75),
            _ => (color_of(self.t, c, n), 0.38),
        };
        let first = l.marks.first().map_or((tint, 0.75), |m| color(m.1, m.2));
        if bend > 1 {
            self.p.add(Shape::line(pts[..bend].to_vec(), Stroke::new(1.4, first.0.gamma_multiply(first.1))));
        }
        let mut from = start.min(self.bottom + 10.0);
        for (i, m) in l.marks.iter().enumerate() {
            let to = l.marks.get(i + 1).map_or(top, |n| self.y(n.0));
            let seg = [pos2(x, from), pos2(x, to.min(from))];
            let (c, a) = color(m.1, m.2);
            let halo = glow + if m.1 == Column::Working { 0.14 } else { 0.0 };
            if halo > 0.0 {
                self.p.line_segment(seg, (5.0 * self.k.max(0.6), c.gamma_multiply(halo)));
            }
            self.p.line_segment(seg, (1.4, c.gamma_multiply(a + glow)));
            from = to.min(from);
        }
        if l.end.is_some() {
            let (c, a) = l.marks.last().map_or((tint, 0.75), |m| color(m.1, m.2));
            self.painter_of(l).line_segment([pos2(x, top), pos2(x, self.top)], (1.4, c.gamma_multiply(a)));
        }
    }

    /// Where a merged lane bends into the one it goes back to.
    fn bend(&self, l: &Lane, e: &End) -> Vec<Pos2> {
        let (x, y, to) = (self.x(l.at), self.y(e.pos), self.slot_x(e.to));
        // The bend grows as its row comes in, so a merge flows out of the top.
        let h = ROW.min(4.0 + y - self.top).min((self.y(l.born) - y).max(2.0));
        curve(pos2(x, y + h), pos2(to, y))
    }

    /// The top of an open lane: a folder and a solid mark while Claude works, a hollow one while it waits for you.
    fn lane_head(&self, l: &Lane) {
        if ramp(self.g.now - l.born_time, 0.4) < 1.0 {
            return;
        }
        let c = pos2(self.x(l.at), self.top);
        let r = 4.0 * self.k;
        let diamond = vec![c - vec2(0.0, r), c + vec2(r, 0.0), c + vec2(0.0, r), c - vec2(r, 0.0)];
        let (column, need) = l.state();
        if column == Column::Working {
            let tint = self.tint(l);
            let ping = (self.g.now as f32 * 0.8 + l.key as f32 * 0.37).fract();
            self.p.circle_stroke(c, r + 5.0 * self.k * ping, (1.2, tint.gamma_multiply(0.6 * (1.0 - ping))));
            self.p.add(Shape::convex_polygon(diamond, tint, Stroke::NONE));
            if self.g.lane_w >= 15.0 {
                parts::folder(&self.p, c - vec2(0.0, 15.0), 10.0, tint.gamma_multiply(0.7));
            }
        } else {
            self.p.add(Shape::convex_polygon(diamond, self.bg, Stroke::new(1.3, color_of(self.t, column, need))));
        }
    }

    /// The dot of work that merged is on the lane it went to, the rest are on their own.
    fn ev_x(&self, e: &Ev, lane: Option<&Lane>) -> f32 {
        let Some(l) = lane else { return self.x(0.0) };
        match &l.end {
            Some(end) if matches!(e.kind, EvKind::Done | EvKind::Back) => self.slot_x(end.to),
            _ => self.x(l.at),
        }
    }

    fn dot(&self, e: &Ev, lane: Option<&Lane>) {
        let (t, p) = (self.t, &self.p);
        let c = pos2(self.ev_x(e, lane), self.y(e.pos));
        let age = self.g.now - e.time;
        let pop = ease_out(ramp(age, 0.25)) * self.k;
        let tint = lane.map_or(t.subtle, |l| self.tint(l));
        let ring = |r: f32, c1: Color32| {
            p.circle_filled(c, r * pop, self.bg);
            p.circle_stroke(c, r * pop, (1.6, c1));
        };
        match e.kind {
            EvKind::File | EvKind::Back => {
                // A change sends out a ring as it lands.
                let k = ramp(age, 0.9);
                p.circle_stroke(c, (3.0 + 10.0 * ease_out(k)) * self.k, (1.4, tint.gamma_multiply(0.8 * (1.0 - k))));
                p.circle_filled(c, 4.0 * pop, tint);
            }
            EvKind::Call | EvKind::Script => {
                let k = ramp(self.g.now - e.grown, 0.7);
                p.circle_stroke(c, (3.0 + 6.0 * ease_out(k)) * self.k, (1.2, tint.gamma_multiply(0.6 * (1.0 - k))));
                p.circle_filled(c, 3.0 * pop, tint);
            }
            EvKind::Fork => ring(4.3, tint),
            EvKind::You => {
                p.circle_filled(c, 4.0 * pop, t.gold);
            }
            EvKind::State(n) => ring(4.2, color_of(t, Column::NeedsYou, n)),
            EvKind::Done => {
                p.circle_filled(c, 4.4 * pop.max(0.7 * self.k), t.gold);
            }
            EvKind::Closed => {
                let s = 3.2 * pop;
                p.line_segment([c - vec2(s, s), c + vec2(s, s)], (1.4, t.muted));
                p.line_segment([c + vec2(s, -s), c + vec2(-s, s)], (1.4, t.muted));
            }
        }
        if e.failed {
            let r = if matches!(e.kind, EvKind::Call | EvKind::Script) { 5.2 } else { 6.3 };
            p.circle_stroke(c, r * self.k, (1.4, t.love));
        }
    }

    fn pill(&self, x: f32, y: f32, s: &str, c: Color32, age: f64, a: f32) -> f32 {
        // A new pill lights up in its color, then calms down to a tint.
        let hot = 1.0 - ramp(age, 1.6);
        let g = parts::cut(&self.p, s, W::SemiBold, 10.5, Color32::PLACEHOLDER, 80.0);
        let r = Rect::from_min_size(pos2(x, y - 8.5), g.size() + vec2(12.0, 0.0));
        let r = Rect::from_min_size(r.min, vec2(r.width(), 17.0));
        let fill = self.bg.blend(Theme::tint(c, 0.18 + 0.72 * hot));
        self.p.rect_filled(r, 5, fill.gamma_multiply(a));
        let ink = self.t.readable(c, self.bg).lerp_to_gamma(self.t.on_accent(c), hot);
        self.p.galley_with_override_text_color(r.center() - g.size() / 2.0, g, ink.gamma_multiply(a));
        r.width()
    }

    /// Returns the label's row for the mouse.
    fn label(&self, e: &Ev, lane: Option<&Lane>, on: bool) -> Option<Rect> {
        let t = self.t;
        let y = self.y(e.pos);
        if self.right - self.text_x < 70.0 || y > self.bottom + ROW {
            return None;
        }
        let age = self.g.now - e.time;
        let a = ((y - self.top) / ROW).min(1.0);
        if a <= 0.0 {
            return None;
        }
        let from = pos2(self.ev_x(e, lane) + 7.0, y);
        let fresh = 1.0 - ramp(self.g.now - e.grown - 1.5, 2.5);
        let line = t.muted.gamma_multiply(a * (0.1 + 0.2 * fresh));
        self.p.line_segment([from, pos2(self.text_x - 5.0, y)], (1.0, line));

        let row = Rect::from_min_max(pos2(self.text_x, y - ROW / 2.0), pos2(self.right, y + ROW / 2.0));
        let wide = row.width() >= 230.0;
        let mut x = self.text_x;
        let word;
        let pill = match e.kind {
            EvKind::State(n) => {
                word = if n == Need::Ask { "allow?".to_string() } else { n.label().to_lowercase() };
                Some((word.as_str(), color_of(t, Column::NeedsYou, n)))
            }
            EvKind::Done => Some(("done", t.gold)),
            EvKind::Closed => Some(("closed", t.muted)),
            EvKind::You => Some(("you", t.gold)),
            _ => None,
        };
        if let Some((word, c)) = pill.filter(|_| wide) {
            x += self.pill(x, y, word, c, age, a) + 7.0;
        } else if pill.is_none() {
            // A fork's text is the name itself.
            if let Some(l) = lane.filter(|_| e.kind != EvKind::Fork) {
                let c = self.tint(l).gamma_multiply(a);
                let g = parts::cut(
                    &self.p,
                    &l.name,
                    W::SemiBold,
                    11.5,
                    c,
                    (row.width() * if wide { 0.3 } else { 0.4 }).min(110.0),
                );
                self.p.galley(pos2(x, y - g.size().y / 2.0), g.clone(), c);
                x += g.size().x + 7.0;
            }
        }
        let (w, size, c) = match e.kind {
            EvKind::Fork => (W::SemiBold, 13.0, t.text),
            EvKind::File | EvKind::Back => (W::Medium, 12.0, t.subtle),
            EvKind::Call | EvKind::Script => (W::Medium, 12.0, t.muted),
            EvKind::Closed => (W::Medium, 12.5, t.muted),
            _ => (W::Medium, 12.5, t.text.lerp_to_gamma(t.subtle, 0.3)),
        };
        // A narrow row has no room for the pill, so its color goes on the text.
        let state = pill.filter(|_| !wide && matches!(e.kind, EvKind::State(_)));
        let c = state.map_or(c, |p| t.readable(p.1, self.bg));
        let c = if on { t.text } else { c }.gamma_multiply(a);
        let text = match e.kind {
            EvKind::Back => format!("{} done", e.text),
            EvKind::You if !wide => format!("You: {}", e.text),
            EvKind::Script => {
                let n = e.shown().len();
                let count = format!("{n} tool{}", if n == 1 { "" } else { "s" });
                let ink = if on { t.text } else { t.subtle }.gamma_multiply(a);
                let g = parts::cut(&self.p, &count, W::MonoMedium, 12.0, ink, (self.right - x).max(0.0));
                self.p.galley(pos2(x, y - g.size().y / 2.0), g.clone(), ink);
                x += g.size().x + 8.0;
                let tools = by_tool(e.shown().iter().map(String::as_str));
                tools.iter().map(|(name, n)| format!("{name} {n}")).collect::<Vec<_>>().join(" \u{00b7} ")
            }
            _ => e.text.clone(),
        };
        let g = parts::cut(&self.p, &text, w, size, c, (self.right - x).max(0.0));
        let at = pos2(x, y - g.size().y / 2.0);
        if e.kind == EvKind::Closed {
            self.p.line_segment([pos2(x, y), pos2(x + g.size().x, y)], (1.0, c));
        }
        self.p.galley(at, g, c);
        Some(row)
    }

    /// Your dot. It sits on the selected card's lane and hops when you go to another card.
    fn you(&self, x: f32, since: f64) {
        let hop = (ramp(self.g.now - since, 0.3) * std::f32::consts::PI).sin() * 8.0;
        let c = pos2(x, self.top - hop);
        let breathe = 0.5 + 0.5 * (self.g.now * 3.2).sin() as f32;
        for (r, a) in [(15.0, 0.05), (11.0, 0.08), (8.0, 0.14)] {
            self.p.circle_filled(c, r + breathe, self.t.gold.gamma_multiply(a));
        }
        self.p.circle_filled(c, 5.0, self.t.gold);
        self.p.circle_filled(c, 1.8, self.t.base);
    }

    fn main_line(&self) {
        let x = self.x(0.0);
        let c = self.t.text.gamma_multiply(0.55);
        self.p.line_segment([pos2(x, self.top), pos2(x, self.bottom + 10.0)], (1.8, c));
        for (pos, at) in &self.g.pulses {
            let k = ramp(self.g.now - at, 1.6);
            let y = self.y(*pos) + ease_out(k) * (self.bottom - self.top) * 0.6;
            let from = (y - 70.0).max(self.y(*pos));
            let gold = self.t.gold.gamma_multiply(0.9 * (1.0 - k));
            let r = Rect::from_min_max(pos2(x - 1.2, from), pos2(x + 1.2, y));
            fade(&self.p, r, Color32::TRANSPARENT, gold);
            self.p.circle_stroke(pos2(x, self.y(*pos)), 6.0 + 34.0 * ease_out(k), (1.2, gold.gamma_multiply(0.5)));
        }
    }
}

fn fade(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    for (at, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}

/// Draws the graph in `body`. Returns a clicked and a double-clicked card.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, body: Rect, fill: Color32) -> (Option<u64>, Option<u64>) {
    let bg = t.base.blend(fill);
    ui.painter().rect_filled(body, 12, bg);
    let area = body.shrink2(vec2(6.0, 8.0));
    let top = area.min.y + 28.0;
    let now = ui.input(|i| i.time);

    let mut g = std::mem::take(&mut app.graph);
    g.rows = ((area.max.y - top) / ROW) as usize;
    let visible = app.visible();
    g.tick(now, &visible);
    let working = visible.iter().filter(|t| t.column == Column::Working).count();

    // Every lane fits: they move closer together before the text gets too narrow to read.
    let x0 = area.min.x + 16.0;
    let text_min = (area.width() * 0.52).clamp(170.0, 420.0);
    let want = ((area.width() - text_min - 30.0) / (g.slots() + 1) as f32).clamp(3.5, 24.0);
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    // Nothing glides into place when you come back from another screen.
    let frame = ui.ctx().cumulative_frame_nr();
    let back = g.lane_w == 0.0 || frame > g.shown + 1;
    g.shown = frame;
    g.lane_w = if back { want } else { g.lane_w + (want - g.lane_w) * (1.0 - (-dt * 6.0).exp()) };
    let x_of = |at: f32| x0 + at * g.lane_w;
    let of = |key: u64| x_of(g.lanes.iter().find(|l| l.key == key).map_or(0.0, |l| l.at));
    let lane = app.selected.and_then(|id| g.lane(id)).map_or(0, |l| l.key);
    let hop = ease_out(ramp(now - g.head.2, 0.3));
    let head_x = if back { of(lane) } else { g.head.0 + (of(g.head.1) - g.head.0) * hop };
    if back {
        g.head = (head_x, lane, now - 1.0);
    } else if lane != g.head.1 {
        g.head = (head_x, lane, now);
    }

    let resp = ui.interact(body, Id::unique("dispatch-graph"), Sense::CLICK);
    let d = Draw {
        p: ui.painter().with_clip_rect(area),
        t,
        g: &g,
        x0,
        top,
        bottom: area.max.y,
        text_x: x_of(g.slots() as f32) + if text_min < 230.0 { 18.0 } else { 26.0 },
        right: area.max.x - 6.0,
        bg,
        k: (g.lane_w / 20.0).clamp(0.7, 1.0),
    };
    let lane_of = |key: u64| g.lanes.iter().find(|l| l.key == key);
    for l in &g.lanes {
        d.lane_line(l, app.selected == Some(l.task));
    }
    d.main_line();
    for e in &g.evs {
        d.dot(e, lane_of(e.lane));
    }
    for l in g.lanes.iter().filter(|l| l.end.as_ref().is_none_or(|e| e.kind == EndKind::Quiet)) {
        Draw { p: d.painter_of(l), ..d }.lane_head(l);
    }
    d.you(head_x, g.head.2);
    let mouse = resp.hover_pos();
    let mut hover = None;
    for e in g.evs.iter().rev() {
        let l = lane_of(e.lane);
        if let Some(row) = d.label(e, l, app.selected == Some(e.task))
            && mouse.is_some_and(|m| row.contains(m))
        {
            hover = Some(e.task);
        }
    }
    if let Some(m) = mouse.filter(|m| m.x < d.text_x - 10.0 && m.x > x0 + g.lane_w * 0.5) {
        let near = |l: &&Lane| l.end.is_none() && (d.x(l.at) - m.x).abs() <= g.lane_w / 2.0;
        hover = g.lanes.iter().find(near).map(|l| l.task);
    }
    // Old rows fade out towards the bottom.
    let low = Rect::from_min_max(pos2(area.min.x, top + (area.max.y - top) * 0.8), area.max);
    fade(&d.p, low, bg.gamma_multiply(0.0), bg);
    if g.lane_w >= 15.0 {
        parts::text(&d.p, pos2(d.x(0.0) - 11.0, top - 16.0), Align2::LEFT_CENTER, "main", W::SemiBold, 11.0, t.muted);
    }

    if working > 0 || g.moving() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    app.graph = g;
    let Some(id) = hover else { return (None, None) };
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    let opened = resp.double_clicked().then_some(id);
    let clicked = resp.clicked().then_some(id);
    (clicked, opened)
}

/// The heading over the graph: what runs and what waits.
pub fn stats(app: &App) -> String {
    let n = |c: Column| app.column(c).len();
    format!("{} working \u{00b7} {} need you", n(Column::Working), n(Column::NeedsYou))
}

/// The two views of the column. Returns true when you clicked the other one.
pub fn switch(ui: &mut Ui, t: &Theme, head: Rect, graph: bool) -> bool {
    let p = ui.painter().clone();
    let y = head.center().y;
    let mut x = head.max.x - 2.0;
    let mut hit = Rect::NOTHING;
    for (s, on) in [("Graph", graph), ("List", !graph)] {
        let c = if on { t.text } else { t.muted };
        let r = parts::text(&p, pos2(x, y), Align2::RIGHT_CENTER, s, W::SemiBold, 12.0, c);
        hit = hit.union(r);
        x = r.min.x - 10.0;
    }
    let r = ui.interact(hit.expand(5.0), Id::unique("dispatch-done-view"), Sense::CLICK);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
