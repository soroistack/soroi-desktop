use eframe::egui::{self, Align2, Color32, CornerRadius, Painter, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::App;
use crate::stats::{self, Day, Range, Source, Summary};
use crate::theme::parts;
use crate::theme::{Theme, W};
use crate::tokens::Counts;

const GAP: f32 = 12.0;
const PAD: f32 = 16.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let now = crate::format::now();
    let range = app.stats.range();
    let login = app.default_account().name.clone();
    let plans = plans(app);
    let monthly = plans.iter().map(|p| p.1).sum();
    let s = stats::summary(range, now, &app.stats.records, &app.stats.rows, &login, monthly);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let mut picked = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let w = ui.available_width();
            picked = header(ui, t, app, range, w);
            ui.add_space(14.0);
            tiles(ui, t, &s, w, app.stats.reading);
            ui.add_space(GAP);
            kinds(ui, t, &s.tokens, w, app.stats.reading);
            ui.add_space(GAP);
            loss(ui, t, &s, &plans, w, app.stats.reading);
            ui.add_space(GAP);
            let wide = w >= 900.0;
            let ch = 240.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, if wide { ch } else { ch * 2.0 + GAP }), Sense::hover());
            let (a, b) = split(r, wide, ch);
            let tasks = |d: &Day| vec![(d.done as f64, t.iris)];
            chart(ui, t, a, "Tasks done per day", &[], &s.days, now, tasks, |d| {
                vec![format!("{} done", d.done), format!("{} started", d.started)]
            });
            let colors = source_colors(t);
            let legend: Vec<(&str, Color32)> = Source::ALL.iter().map(|x| x.label()).zip(colors).collect();
            let usage = |d: &Day| d.usage.iter().zip(colors).map(|(v, c)| (*v, c)).collect();
            let title =
                if app.stats.reading { "Token use per day  \u{00b7}  reading logs" } else { "Token use per day" };
            chart(ui, t, b, title, &legend, &s.days, now, usage, |d| {
                Source::ALL
                    .iter()
                    .zip(d.usage)
                    .zip(d.chats)
                    .map(|((x, v), n)| {
                        format!("{}  {}  \u{00b7}  {}", x.label(), stats::short(v), crate::format::count(n, "chat"))
                    })
                    .collect()
            });
            ui.add_space(GAP);
            lists(ui, t, app, &s, w);
            ui.add_space(10.0);
            note(ui, t, w);
        });
    });
    if let Some(r) = picked {
        app.stats.range = Some(r);
    }
}

fn source_colors(t: &Theme) -> [Color32; 3] {
    [t.iris, t.foam, t.muted]
}

fn split(r: Rect, wide: bool, h: f32) -> (Rect, Rect) {
    if wide {
        let w = (r.width() - GAP) / 2.0;
        (Rect::from_min_size(r.min, vec2(w, h)), Rect::from_min_size(pos2(r.min.x + w + GAP, r.min.y), vec2(w, h)))
    } else {
        (
            Rect::from_min_size(r.min, vec2(r.width(), h)),
            Rect::from_min_size(pos2(r.min.x, r.min.y + h + GAP), vec2(r.width(), h)),
        )
    }
}

/// The range tabs. Returns the one clicked.
fn header(ui: &mut Ui, t: &Theme, app: &App, range: Range, w: f32) -> Option<Range> {
    let (r, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    let title = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "Stats", W::Bold, 18.0, t.text);
    let mut x = title.max.x + 18.0;
    let mut clicked = None;
    for (i, rg) in Range::ALL.into_iter().enumerate() {
        let label = rg.label();
        let size = parts::text_size(&p, label, W::SemiBold, 13.0);
        let tab = Rect::from_min_size(pos2(x, r.min.y + 1.0), vec2(size.x + 24.0, 30.0));
        let on = rg == range;
        let fill = if on { t.surface.lerp_to_gamma(t.iris, 0.14) } else { t.surface };
        p.rect_filled(tab, 8, fill);
        parts::text(
            &p,
            tab.center(),
            Align2::CENTER_CENTER,
            label,
            W::SemiBold,
            13.0,
            if on { t.text } else { t.muted },
        );
        let resp = ui.interact(tab, egui::Id::unique(("dispatch-stats-range", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(rg);
        }
        x = tab.max.x + 6.0;
    }
    let n = app.stats.records.len();
    let side = if n == 0 { String::new() } else { crate::format::count(n, "task") + " in the history" };
    if x + parts::text_size(&p, &side, W::Medium, 12.0).x + 20.0 < r.max.x {
        parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, &side, W::Medium, 12.0, t.muted);
    }
    clicked
}

fn tiles(ui: &mut Ui, t: &Theme, s: &Summary, w: f32, reading: bool) {
    let usage = s.tokens.weighted();
    let dispatch = if usage > 0.0 { s.by_source[0].weighted() / usage * 100.0 } else { 0.0 };
    let tokens = |v: String| if reading { "\u{2026}".to_string() } else { v };
    let chats: usize = s.chats.iter().sum();
    let per_chat = |used: f64, n: usize| if n == 0 { "-".to_string() } else { stats::short(used / n as f64) };
    let sources = |f: &dyn Fn(usize) -> String| {
        Source::ALL.iter().filter(|x| s.chats[**x as usize] > 0).map(|x| f(*x as usize)).collect::<Vec<_>>().join(", ")
    };
    let items = [
        ("Tasks done", s.done.to_string(), format!("{} started", s.started)),
        (
            "Time to done",
            s.median_done.map_or("-".to_string(), stats::span_text),
            "middle task, from start to Done".to_string(),
        ),
        ("Chats", tokens(chats.to_string()), sources(&|i| format!("{} {}", s.chats[i], Source::ALL[i].label()))),
        ("Token use", tokens(stats::short(usage)), "weighted by API price, output 5\u{00d7}".to_string()),
        (
            "Tokens per chat",
            tokens(per_chat(usage, chats)),
            sources(&|i| format!("{} {}", Source::ALL[i].label(), per_chat(s.by_source[i].weighted(), s.chats[i]))),
        ),
        (
            "Requests",
            tokens(stats::short(s.tokens.requests as f64)),
            if reading {
                "reading Claude Code logs".into()
            } else {
                format!("{dispatch:.0} % of token use in Dispatch")
            },
        ),
    ];
    let per_row = if w >= 760.0 { 3 } else { 2 };
    let rows = items.len().div_ceil(per_row);
    let h = 88.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, rows as f32 * h + (rows - 1) as f32 * GAP), Sense::hover());
    let tw = (w - GAP * (per_row - 1) as f32) / per_row as f32;
    let p = ui.painter();
    for (i, (label, value, sub)) in items.iter().enumerate() {
        let (cx, cy) = ((i % per_row) as f32, (i / per_row) as f32);
        let b = Rect::from_min_size(pos2(r.min.x + cx * (tw + GAP), r.min.y + cy * (h + GAP)), vec2(tw, h));
        p.rect_filled(b, 10, t.surface);
        let p = p.with_clip_rect(b.shrink(1.0));
        parts::text(&p, pos2(b.min.x + PAD, b.min.y + 20.0), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
        parts::text(&p, pos2(b.min.x + PAD, b.min.y + 47.0), Align2::LEFT_CENTER, value, W::Bold, 26.0, t.text);
        parts::text(&p, pos2(b.min.x + PAD, b.max.y - 15.0), Align2::LEFT_CENTER, sub, W::Medium, 11.5, t.subtle);
    }
}

/// Token use split into cache hits, cache writes, fresh input and output. The bar shows each
/// kind's share of the weighted use; the columns show the raw token counts.
fn kinds(ui: &mut Ui, t: &Theme, c: &Counts, w: f32, reading: bool) {
    let names = [("Cache hits", t.foam), ("Cache writes", t.rose), ("Input", t.iris), ("Output", t.gold)];
    let items: Vec<_> = names.iter().zip(c.kinds()).map(|((name, color), (n, v))| (*name, n, v, *color)).collect();
    let used = c.weighted();
    let sent = c.read + c.write_5m + c.write_1h + c.input;
    let (b, _) = ui.allocate_exact_size(vec2(w, 132.0), Sense::hover());
    let p = ui.painter().with_clip_rect(b);
    p.rect_filled(b, 10, t.surface);
    let y = b.min.y + 22.0;
    let tr = parts::text(&p, pos2(b.min.x + PAD, y), Align2::LEFT_CENTER, "Token types", W::SemiBold, 13.0, t.text);
    let unit = "bar: share of token use";
    parts::text(&p, pos2(tr.max.x + 8.0, y), Align2::LEFT_CENTER, unit, W::Medium, 11.5, t.muted);
    if !reading && sent > 0 {
        let hit = format!("{:.0} % of input read from cache", c.read as f64 / sent as f64 * 100.0);
        parts::text(&p, pos2(b.max.x - PAD, y), Align2::RIGHT_CENTER, &hit, W::Medium, 11.5, t.subtle);
    }
    let track = Rect::from_min_max(pos2(b.min.x + PAD, b.min.y + 42.0), pos2(b.max.x - PAD, b.min.y + 50.0));
    p.rect_filled(track, 3, t.base.lerp_to_gamma(t.surface, 0.5));
    if used > 0.0 && !reading {
        let shown: Vec<_> = items.iter().filter(|i| i.2 > 0.0).collect();
        let mut x = track.min.x;
        for (k, (_, _, v, color)) in shown.iter().enumerate() {
            let sw = (track.width() * (*v / used) as f32).max(3.0);
            // A 2 px gap of panel color keeps the segments apart.
            let right = if k + 1 == shown.len() { track.max.x } else { (x + sw - 2.0).min(track.max.x) };
            p.rect_filled(Rect::from_min_max(pos2(x, track.min.y), pos2(right, track.max.y)), 2, *color);
            x += sw;
        }
    }
    let cw = (b.width() - 2.0 * PAD) / items.len() as f32;
    for (k, (name, n, v, color)) in items.iter().enumerate() {
        let x = b.min.x + PAD + cw * k as f32;
        let dot = Rect::from_center_size(pos2(x + 4.0, b.min.y + 72.0), vec2(8.0, 8.0));
        p.rect_filled(dot, 2, *color);
        parts::text(&p, pos2(x + 14.0, b.min.y + 72.0), Align2::LEFT_CENTER, name, W::Medium, 12.0, t.muted);
        let value = if reading { "\u{2026}".to_string() } else { stats::short(*n as f64) };
        parts::text(&p, pos2(x, b.min.y + 96.0), Align2::LEFT_CENTER, &value, W::Bold, 20.0, t.text);
        let share = match v / used * 100.0 {
            _ if used <= 0.0 || reading => String::new(),
            x if x > 0.0 && x < 1.0 => "under 1 % of use".to_string(),
            x => format!("{x:.0} % of use"),
        };
        parts::text(&p, pos2(x, b.max.y - 14.0), Align2::LEFT_CENTER, &share, W::Medium, 11.5, t.subtle);
    }
}

/// The plans of all logins, one per e-mail: two folders can hold the same login.
fn plans(app: &App) -> Vec<(&'static str, f64)> {
    let mut seen = std::collections::HashSet::new();
    app.accounts.iter().filter(|a| seen.insert(a.email.as_str())).filter_map(|a| a.plan).collect()
}

/// What your tokens would cost on the Claude API, against what the plans cost for the same days.
fn loss(ui: &mut Ui, t: &Theme, s: &Summary, plans: &[(&str, f64)], w: f32, reading: bool) {
    let (b, _) = ui.allocate_exact_size(vec2(w, 112.0), Sense::hover());
    let p = ui.painter().with_clip_rect(b);
    p.rect_filled(b, 10, t.surface);
    let y = b.min.y + 22.0;
    let lost = s.api_price - s.paid;
    let title = if lost >= 0.0 { "Claude's loss on you" } else { "Claude's profit on you" };
    let tr = parts::text(&p, pos2(b.min.x + PAD, y), Align2::LEFT_CENTER, title, W::SemiBold, 13.0, t.text);
    let unit = "your tokens at API prices, minus what you paid";
    parts::text(&p, pos2(tr.max.x + 8.0, y), Align2::LEFT_CENTER, unit, W::Medium, 11.5, t.muted);
    let names: Vec<&str> = plans.iter().map(|p| p.0).collect();
    let side = if plans.is_empty() {
        "no plan found".to_string()
    } else {
        format!("{}, {} a month", names.join(" + "), dollars(plans.iter().map(|p| p.1).sum()))
    };
    parts::text(&p, pos2(b.max.x - PAD, y), Align2::RIGHT_CENTER, &side, W::Medium, 11.5, t.subtle);
    let times = if s.paid > 0.0 { format!("{:.1}\u{00d7}", s.api_price / s.paid) } else { "-".to_string() };
    let items = [
        (
            if lost >= 0.0 { "Lost" } else { "Earned" },
            format!("{}{}", if lost >= 0.0 { "-" } else { "+" }, dollars(lost.abs())),
            if lost >= 0.0 { t.love } else { t.foam },
        ),
        ("At API prices", dollars(s.api_price), t.text),
        ("You paid", dollars(s.paid), t.text),
        ("Times what you paid", times, t.text),
    ];
    let cw = (b.width() - 2.0 * PAD) / items.len() as f32;
    for (k, (name, value, color)) in items.iter().enumerate() {
        let x = b.min.x + PAD + cw * k as f32;
        parts::text(&p, pos2(x, b.min.y + 56.0), Align2::LEFT_CENTER, name, W::Medium, 12.0, t.muted);
        let value = if reading { "\u{2026}" } else { value };
        parts::text(&p, pos2(x, b.min.y + 84.0), Align2::LEFT_CENTER, value, W::Bold, 22.0, *color);
    }
}

/// `$4.20` under ten dollars, else whole dollars: `$12,345`.
fn dollars(v: f64) -> String {
    if v < 10.0 {
        return format!("${v:.2}");
    }
    let digits = format!("{:.0}", v);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("${out}")
}

/// A bar chart by day: stacked segments per bar, one axis, a tooltip on hover.
#[allow(clippy::too_many_arguments)]
fn chart(
    ui: &mut Ui,
    t: &Theme,
    r: Rect,
    title: &str,
    legend: &[(&str, Color32)],
    days: &[Day],
    now: i64,
    values: impl Fn(&Day) -> Vec<(f64, Color32)>,
    tip: impl Fn(&Day) -> Vec<String>,
) {
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 10, t.surface);
    parts::text(&p, pos2(r.min.x + PAD, r.min.y + 22.0), Align2::LEFT_CENTER, title, W::SemiBold, 13.0, t.text);
    let mut lx = r.max.x - PAD;
    for (name, c) in legend.iter().rev() {
        let tr = parts::text(&p, pos2(lx, r.min.y + 22.0), Align2::RIGHT_CENTER, name, W::Medium, 11.5, t.subtle);
        let dot = Rect::from_center_size(pos2(tr.min.x - 9.0, r.min.y + 22.0), vec2(8.0, 8.0));
        p.rect_filled(dot, 2, *c);
        lx = dot.min.x - 14.0;
    }
    let max = days.iter().map(|d| values(d).iter().map(|v| v.0).sum::<f64>()).fold(0.0, f64::max);
    let top = nice(max);
    let plot = Rect::from_min_max(pos2(r.min.x + PAD + 44.0, r.min.y + 46.0), pos2(r.max.x - PAD, r.max.y - 34.0));
    for k in 0..=2 {
        let v = top * k as f64 / 2.0;
        let y = plot.max.y - plot.height() * k as f32 / 2.0;
        p.line_segment([pos2(plot.min.x, y), pos2(plot.max.x, y)], (1.0, t.hl_low));
        let label = if top < 10.0 { format!("{v:.1}").trim_end_matches(".0").to_string() } else { stats::short(v) };
        parts::text(&p, pos2(plot.min.x - 8.0, y), Align2::RIGHT_CENTER, &label, W::Medium, 11.0, t.muted);
    }
    if days.is_empty() {
        return;
    }
    let n = days.len() as f32;
    let slot = plot.width() / n;
    let bar = (slot * 0.62).clamp(2.0, 28.0);
    let today = crate::tokens::day_of(now);
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|h| plot.expand2(vec2(0.0, 8.0)).contains(*h));
    let mut hovered = None;
    for (i, d) in days.iter().enumerate() {
        let cx = plot.min.x + slot * (i as f32 + 0.5);
        let col = Rect::from_center_size(pos2(cx, plot.center().y), vec2(slot, plot.height()));
        let on = hover.is_some_and(|h| h.x >= col.min.x && h.x < col.max.x);
        if on {
            p.rect_filled(col, 4, t.base.lerp_to_gamma(t.surface, 0.4));
            hovered = Some((i, cx));
        }
        let segs: Vec<(f64, Color32)> = values(d).into_iter().filter(|v| v.0 > 0.0).collect();
        let mut y = plot.max.y;
        for (k, (v, c)) in segs.iter().enumerate() {
            let h = if top > 0.0 { (*v / top) as f32 * plot.height() } else { 0.0 };
            let h = h.max(2.0);
            let last = k + 1 == segs.len();
            let seg = Rect::from_min_max(pos2(cx - bar / 2.0, y - h), pos2(cx + bar / 2.0, y));
            // A 2 px gap of panel color between stacked segments keeps them apart.
            let seg = if k > 0 { Rect::from_min_max(seg.min, pos2(seg.max.x, seg.max.y - 2.0)) } else { seg };
            let radius = if last { CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 } } else { CornerRadius::ZERO };
            p.rect_filled(seg, radius, *c);
            y -= h;
        }
        let label = match d.day {
            x if x == today => Some("Today".to_string()),
            _ if i == 0 || (days.len() > 10 && i == days.len() / 2) || days.len() <= 10 => {
                Some(day_label(d.day, days.len() <= 10))
            }
            _ => None,
        };
        if let Some(l) = label {
            parts::text(&p, pos2(cx, plot.max.y + 14.0), Align2::CENTER_CENTER, &l, W::Medium, 11.0, t.muted);
        }
    }
    if let Some((i, cx)) = hovered {
        let d = &days[i];
        let mut lines = vec![day_label(d.day, false)];
        lines.extend(tip(d));
        tooltip(ui, t, r, pos2(cx, plot.min.y), &lines);
    }
}

fn tooltip(ui: &mut Ui, t: &Theme, panel: Rect, at: egui::Pos2, lines: &[String]) {
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dispatch-stats-tip")));
    let w = lines.iter().map(|l| parts::text_size(&p, l, W::Medium, 12.0).x).fold(0.0, f32::max) + 24.0;
    let h = lines.len() as f32 * 18.0 + 14.0;
    let mut x = at.x + 12.0;
    if x + w > panel.max.x {
        x = at.x - 12.0 - w;
    }
    let b = Rect::from_min_size(pos2(x, at.y), vec2(w, h));
    p.rect_filled(b, 8, t.overlay);
    for (k, l) in lines.iter().enumerate() {
        let (wt, c) = if k == 0 { (W::SemiBold, t.text) } else { (W::Medium, t.subtle) };
        parts::text(&p, pos2(b.min.x + 12.0, b.min.y + 16.0 + 18.0 * k as f32), Align2::LEFT_CENTER, l, wt, 12.0, c);
    }
}

/// The lists under the charts: tasks and models by token use, logins by tasks done.
fn lists(ui: &mut Ui, t: &Theme, app: &App, s: &Summary, w: f32) {
    let max = s.tasks.first().map_or(1.0, |x| x.1).max(1.0);
    let tasks: Vec<(String, String, f32)> =
        s.tasks.iter().take(5).map(|(name, v)| (name.clone(), stats::short(*v), (*v / max) as f32)).collect();
    let total: f64 = s.models.iter().map(|m| m.1).sum();
    let models: Vec<(String, String, f32)> = s
        .models
        .iter()
        .take(5)
        .map(|(m, v)| (m.clone(), format!("{:.0} %", v / total.max(1.0) * 100.0), (*v / total.max(1.0)) as f32))
        .collect();
    let logins: Vec<(String, String, f32)> = top(&s.logins, |n| n.to_string())
        .into_iter()
        .map(|(name, v, f)| {
            let shown = app.accounts.iter().find(|a| a.name == name).map_or(name, |a| a.shown().to_string());
            (shown, v, f)
        })
        .collect();
    let panels = [
        ("Biggest tasks", "token use", tasks),
        ("Models", "share of token use", models),
        ("Logins", "tasks done", logins),
    ];
    let per_row = if w >= 900.0 { 3 } else { 1 };
    let h = 52.0 + 5.0 * 34.0;
    let rows = panels.len().div_ceil(per_row);
    let (r, _) = ui.allocate_exact_size(vec2(w, rows as f32 * h + (rows - 1) as f32 * GAP), Sense::hover());
    let pw = (w - GAP * (per_row - 1) as f32) / per_row as f32;
    let p = ui.painter();
    for (i, (title, unit, items)) in panels.iter().enumerate() {
        let (cx, cy) = ((i % per_row) as f32, (i / per_row) as f32);
        let b = Rect::from_min_size(pos2(r.min.x + cx * (pw + GAP), r.min.y + cy * (h + GAP)), vec2(pw, h));
        list(&p.with_clip_rect(b), t, b, title, unit, items);
    }
}

fn top(v: &[(String, usize)], f: impl Fn(usize) -> String) -> Vec<(String, String, f32)> {
    let max = v.first().map_or(1, |x| x.1).max(1) as f32;
    v.iter().take(5).map(|(name, n)| (name.clone(), f(*n), *n as f32 / max)).collect()
}

fn list(p: &Painter, t: &Theme, b: Rect, title: &str, unit: &str, items: &[(String, String, f32)]) {
    p.rect_filled(b, 10, t.surface);
    let tr = parts::text(p, pos2(b.min.x + PAD, b.min.y + 22.0), Align2::LEFT_CENTER, title, W::SemiBold, 13.0, t.text);
    parts::text(p, pos2(tr.max.x + 8.0, b.min.y + 22.0), Align2::LEFT_CENTER, unit, W::Medium, 11.5, t.muted);
    if items.is_empty() {
        parts::text(
            p,
            pos2(b.min.x + PAD, b.min.y + 58.0),
            Align2::LEFT_CENTER,
            "Nothing in this time",
            W::Medium,
            12.5,
            t.muted,
        );
        return;
    }
    for (k, (name, value, frac)) in items.iter().enumerate() {
        let y = b.min.y + 52.0 + 34.0 * k as f32;
        let row = Rect::from_min_max(pos2(b.min.x + PAD, y), pos2(b.max.x - PAD, y + 28.0));
        let vr =
            parts::text(p, pos2(row.max.x, row.min.y + 10.0), Align2::RIGHT_CENTER, value, W::SemiBold, 12.5, t.text);
        let clip = Rect::from_min_max(row.min, pos2(vr.min.x - 12.0, row.max.y));
        parts::text(
            &p.with_clip_rect(clip),
            pos2(row.min.x, row.min.y + 10.0),
            Align2::LEFT_CENTER,
            name,
            W::Medium,
            12.5,
            t.subtle,
        );
        let track = Rect::from_min_max(pos2(row.min.x, row.max.y - 4.0), pos2(row.max.x, row.max.y));
        p.rect_filled(track, 2, t.base.lerp_to_gamma(t.surface, 0.5));
        let fill =
            Rect::from_min_max(track.min, pos2(track.min.x + track.width() * frac.clamp(0.02, 1.0), track.max.y));
        p.rect_filled(fill, 2, t.iris.gamma_multiply(0.8));
    }
}

fn note(ui: &mut Ui, t: &Theme, w: f32) {
    let s = "Tokens come from Claude Code's session logs on this computer, for every login. Dispatch: its own tasks. \
             Terminal: interactive claude. Other: claude -p scripts, background jobs and Dispatch tasks deleted \
             before Dispatch kept a history. Claude's loss uses API list prices from November 2026 and each \
             login's plan from Claude Code's account info.";
    let g = parts::wrapped(ui.painter(), s, W::Medium, 11.5, t.muted, w, 4);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 4.0), Sense::hover());
    ui.painter().galley(r.min, g, t.muted);
}

/// The axis top: the max rounded up to 1, 2 or 5 times a power of ten.
fn nice(max: f64) -> f64 {
    if max <= 0.0 {
        return 2.0;
    }
    let e = 10f64.powf(max.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * e).find(|v| *v >= max).unwrap_or(10.0 * e)
}

/// `Dec 7`, or `Mon 7` when `weekday`.
fn day_label(day: i64, weekday: bool) -> String {
    let at = day * 86_400 + 43_200;
    let tm = crate::usage::local(at);
    if weekday {
        let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        format!("{} {}", names[tm.tm_wday.clamp(0, 6) as usize], tm.tm_mday)
    } else {
        crate::format::date(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_tops() {
        assert_eq!(nice(0.0), 2.0);
        assert_eq!(nice(7.0), 10.0);
        assert_eq!(nice(3.0), 5.0);
        assert_eq!(nice(1.5e8), 2.0e8);
        assert_eq!(dollars(4.2), "$4.20");
        assert_eq!(dollars(1_234_567.4), "$1,234,567");
    }
}
