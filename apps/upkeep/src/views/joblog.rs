//! The progress of a background job: its stages, one tile per package, and the raw output on request.
//! It can fold into a small card in the corner. It ends with the result, or with the output after a failure.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::emath::easing;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    Ui, Vec2, pos2, vec2,
};

use super::packages::spinner;
use super::steps;
use crate::app::{App, JobLog};
use crate::progress::{Progress, Stage, State};
use crate::format;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const WIDTH: f32 = 600.0;
const ROW: f32 = 26.0;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(log) = &mut app.log else { return };
    let since_done = done_for(log);
    if log.ok.is_none() || log.finished.is_some() && since_done.is_none_or(|s| s < 1.5) {
        ctx.request_repaint_after(Duration::from_millis(33));
    }
    let mut close = false;
    let mut copy = false;
    let mut act = None;
    if log.hidden && log.ok.is_none() {
        corner(ctx, t, log);
        return;
    }
    // The top stays put while parts below come and go, so the dialog grows down instead of jumping.
    let top = (ctx.content_rect().height() * 0.5 - 240.0).max(24.0);
    // The start time keeps the animations of two jobs apart.
    let id = Id::unique("upkeep-progress");
    let run = id.with(log.started);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top)))
        .backdrop_color(t.shade(110))
        .frame(Frame::NONE.fill(t.surface).corner_radius(14).inner_margin(Margin::same(24)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(layout::dialog_width(ctx, WIDTH));
            ui.spacing_mut().item_spacing.y = 0.0;
            let failed = log.ok == Some(false);
            head(ui, t, log, &mut close);
            ui.add_space(20.0);
            let frac = ctx.animate_value_with_time(run.with("frac"), log.progress.fraction(), ROLL);
            hero(ui, t, log, frac, since_done);
            ui.add_space(14.0);
            stage_bar(ui, t, run, &log.progress, frac, failed, since_done);
            smooth(ui, id.with("body"), |ui| {
                // The rows below already show every package of a small job.
                if log.progress.items.len() > 5 {
                    ui.add_space(18.0);
                    tiles(ui, t, run, &log.progress, failed, since_done);
                }
                if log.ok.is_none() && !log.details {
                    if log.progress.downloading() {
                        ui.add_space(14.0);
                        downloads(ui, t, run, &log.progress);
                    } else if !log.progress.started.is_empty() {
                        ui.add_space(14.0);
                        packages(ui, t, run, log);
                    }
                }
            });
            let left = steps::after(&log.after);
            if since_done.is_some() && !left.is_empty() {
                ui.add_space(18.0);
                act = steps::show(ui, t, &left);
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if !failed && parts::button(ui, t, if log.details { "Hide output" } else { "Show output" }, Btn::Ghost, None, None).clicked() {
                    log.details = !log.details;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if failed {
                        if parts::button(ui, t, "Close", Btn::Secondary, None, Some("Esc")).clicked() {
                            close = true;
                        }
                        if parts::button(ui, t, "Copy output", Btn::Ghost, Some(Icon::Copy), None).clicked() {
                            copy = true;
                        }
                    } else if since_done.is_some() && parts::button(ui, t, "Done", Btn::Primary, None, Some("Enter")).clicked() {
                        close = true;
                    }
                });
            });
            smooth(ui, id.with("output"), |ui| {
                if log.details || failed {
                    ui.add_space(10.0);
                    output(ui, t, &log.lines);
                }
            });
        });
    if modal.should_close() {
        if log.ok.is_none() {
            log.hidden = true;
        } else {
            close = true;
        }
    }
    if copy {
        let text = log.lines.join("\n");
        ctx.copy_text(text);
        app.toast(true, "Copied", "The whole output");
    }
    if close {
        app.log = None;
    }
    app.step(ctx, act);
}

/// How long the percent rolls to a new value.
const ROLL: f32 = 0.45;

/// Seconds since the job showed as done: every stage is done and the percent rolled to 100. `None` before that.
fn done_for(log: &JobLog) -> Option<f32> {
    let since = log.finished.filter(|_| log.progress.complete)?.elapsed().as_secs_f32() - ROLL;
    (since >= 0.0).then_some(since)
}

fn clock(s: u64) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

fn elapsed(log: &JobLog) -> String {
    clock(log.took.unwrap_or_else(|| log.started.elapsed()).as_secs())
}

/// 0 to 1 while `s` runs from `from` to `from + len`.
fn phase(s: f32, from: f32, len: f32) -> f32 {
    ((s - from) / len).clamp(0.0, 1.0)
}

/// Up and back down again over 0 to 1.
fn bump(k: f32) -> f32 {
    (k * std::f32::consts::PI).sin().max(0.0)
}

fn head(ui: &mut Ui, t: &Theme, log: &mut JobLog, close: &mut bool) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            let p = &log.progress;
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(&log.title).font(font(W::SemiBold, 17.0)).color(t.text));
            let sub = match log.ok {
                Some(false) => "The output below shows why.".to_string(),
                Some(true) => format!("Took {}", elapsed(log)),
                None if p.now.is_empty() => format!("{}…", p.stage.doing()),
                None => format!("{} · {}", p.stage.doing(), p.now),
            };
            ui.add(egui::Label::new(RichText::new(sub).font(font(W::Medium, 12.5)).color(t.subtle)).truncate());
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if log.ok.is_none() {
                if parts::icon_button(ui, t, Icon::Minus, false).on_hover_text("Hide. The job keeps running").clicked() {
                    log.hidden = true;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(elapsed(log)).font(font(W::Mono, 12.0)).color(t.muted));
            } else if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Close").clicked() {
                *close = true;
            }
        });
    });
}

/// The big percent with the counts beside it. After a good end a check and the result take its place.
fn hero(ui: &mut Ui, t: &Theme, log: &JobLog, frac: f32, since_done: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let painter = ui.painter();
    let p = &log.progress;
    if let Some(s) = since_done {
        let c = pos2(rect.min.x + 22.0, rect.center().y);
        let ring = easing::cubic_out(phase(s, 0.1, 0.7));
        painter.circle_stroke(c, 20.0 + 22.0 * ring, Stroke::new(2.0, Theme::tint(t.foam, 0.6 * (1.0 - ring))));
        painter.circle_filled(c, 11.0 * (easing::back_out(phase(s, 0.0, 0.4)) + easing::cubic_out(phase(s, 0.0, 0.4))), t.foam);
        check(painter, c, 24.0, phase(s, 0.18, 0.26), Stroke::new(3.0, t.on_accent(t.foam)));
        let result = match p.items.as_slice() {
            [] => "Nothing to do".to_string(),
            [i] => format!("{} {}", i.name, log.job.did()),
            all => format!("{} packages {}", all.len(), log.job.did()),
        };
        let k = easing::cubic_out(phase(s, 0.12, 0.35));
        let g = fit(painter, &result, W::Bold, 24.0, t.text, rect.width() - 62.0);
        painter.galley_with_override_text_color(pos2(rect.min.x + 52.0 + 10.0 * k, c.y - g.size().y / 2.0), g, t.text.gamma_multiply(k));
        return;
    }
    let failed = log.ok == Some(false);
    let pct = format!("{}", (frac * 100.0).round() as u32);
    let color = if failed { t.love } else { t.text };
    let big = parts::text(painter, rect.left_center(), Align2::LEFT_CENTER, &pct, W::Bold, 44.0, color);
    parts::text(painter, pos2(big.max.x + 3.0, big.max.y - 7.0), Align2::LEFT_BOTTOM, "%", W::SemiBold, 20.0, t.muted);
    let bar = p.total.as_ref().or(p.downloads.last().filter(|_| p.downloads.len() == 1)).filter(|_| p.stage == Stage::Download);
    let (mut main, mut more) = (String::new(), Vec::new());
    if let Some(b) = bar {
        main = match b.size() {
            Some(s) => format!("{} of {}", format::size(b.done), format::size(s)),
            None => format::size(b.done),
        };
        if b.rate > 0 {
            more.push(format!("{}/s", format::size(b.rate)));
        }
        if let Some(e) = b.eta.filter(|e| *e > 0) {
            more.push(format!("{} left", clock(e as u64)));
        }
    } else if !p.items.is_empty() {
        main = format!("{} of {}", p.done(), format::count(p.items.len(), "package", "packages"));
    } else if let Some((k, n)) = p.step {
        main = format!("Step {k} of {n}");
    }
    let more = more.join(" · ");
    if more.is_empty() {
        parts::text(painter, rect.right_bottom() - vec2(0.0, 5.0), Align2::RIGHT_BOTTOM, &main, W::SemiBold, 14.0, t.text);
    } else {
        parts::text(painter, rect.right_bottom() - vec2(0.0, 23.0), Align2::RIGHT_BOTTOM, &main, W::SemiBold, 14.0, t.text);
        parts::text(painter, rect.right_bottom() - vec2(0.0, 5.0), Align2::RIGHT_BOTTOM, &more, W::Medium, 12.0, t.muted);
    }
}

/// A check that draws itself from 0 to 1.
fn check(painter: &egui::Painter, c: Pos2, size: f32, k: f32, stroke: Stroke) {
    if k <= 0.0 {
        return;
    }
    let u = size / 16.0;
    let pt = |x: f32, y: f32| c + vec2((x - 8.0) * u, (y - 8.0) * u);
    let (a, b, d) = (pt(3.5, 8.5), pt(6.5, 11.5), pt(12.5, 4.5));
    // The short leg is a third of the whole line.
    let mut line = vec![a, a.lerp(b, (k * 3.0).min(1.0))];
    if k > 1.0 / 3.0 {
        line.push(b.lerp(d, (k * 3.0 - 1.0) / 2.0));
    }
    painter.add(egui::Shape::line(line, stroke));
}

/// Text cut to `width`.
fn fit(painter: &egui::Painter, s: &str, w: W, size: f32, c: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

/// One bar for the whole job, split into its stages. A full stage pops and turns into the done color.
fn stage_bar(ui: &mut Ui, t: &Theme, id: Id, p: &Progress, frac: f32, failed: bool, since_done: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    let gap = 4.0;
    let sum: f32 = p.stages.iter().map(|s| s.weight()).sum();
    let unit = (rect.width() - gap * (p.stages.len() - 1) as f32) / sum;
    let cur = if p.complete { p.stages.len() } else { p.stages.iter().position(|s| *s == p.stage).unwrap_or(0) };
    let (mut x, mut before) = (rect.min.x, 0.0);
    for (i, s) in p.stages.iter().enumerate() {
        let w = unit * s.weight();
        let fill = ((frac * sum - before) / s.weight()).clamp(0.0, 1.0);
        let full = i < cur && fill > 0.995;
        let k = ui.ctx().animate_bool_with_time(id.with(("stage", i)), full, 0.4);
        let seg = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, 10.0)).expand2(vec2(0.0, 3.0 * bump(k)));
        let round = CornerRadius::same(5);
        let now = i == cur && !failed;
        let track = if now { Theme::tint(t.iris, 0.16 + 0.10 * ((time * 2.4).sin() * 0.5 + 0.5)) } else { t.hl_med.gamma_multiply(0.6) };
        painter.rect_filled(seg, round, track);
        let color = if failed && i == cur { t.love } else { t.iris.lerp_to_gamma(t.foam, k) };
        // A failed stage always shows some red, also when it stopped at its start.
        let fill = if failed && i == cur { fill.max(10.0 / w) } else { fill };
        if fill > 0.0 {
            let done = Rect::from_min_size(seg.min, vec2((seg.width() * fill).max(10.0), seg.height()));
            let color = color.lerp_to_gamma(t.text, 0.45 * bump(k));
            painter.rect_filled(done, round, color);
            if now {
                // A soft light runs over the filled part, so a long step still looks alive.
                light(painter, done, done.min.x + (time * 0.6).fract() * (done.width() + 60.0) - 30.0, 30.0, color, t.text, 0.3);
            }
            if let Some(s) = since_done {
                light(painter, done, rect.min.x + phase(s, 0.1, 0.7) * (rect.width() + 160.0) - 80.0, 80.0, color, t.text, 0.7);
            }
        }
        let (weight, c) = match i.cmp(&cur) {
            Ordering::Less => (W::Medium, t.subtle),
            Ordering::Equal if failed => (W::SemiBold, t.love),
            Ordering::Equal => (W::SemiBold, t.text),
            Ordering::Greater => (W::Medium, t.muted),
        };
        // A narrow bar has room for the name of the current stage only.
        if unit >= 62.0 || i == cur {
            let base = pos2(x + 1.0, rect.max.y - 7.0);
            check(painter, base + vec2(5.0, 0.0), 12.0, k, Stroke::new(1.6, t.foam));
            parts::text(painter, base + vec2(14.0 * easing::cubic_out(k), 0.0), Align2::LEFT_CENTER, s.label(), weight, 11.5, c);
        }
        x += w + gap;
        before += s.weight();
    }
}

/// A soft band around `x` on a bar of color `on`, off its round ends. It peaks at `strength` toward `to`.
fn light(painter: &egui::Painter, bar: Rect, x: f32, half: f32, on: Color32, to: Color32, strength: f32) {
    let bar = bar.shrink2(vec2(5.0, 0.0));
    if bar.width() <= 0.0 || x + half <= bar.min.x || x - half >= bar.max.x {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for at in [x - half, x, x + half] {
        let at = at.clamp(bar.min.x, bar.max.x);
        let c = on.lerp_to_gamma(to, strength * (1.0 - (at - x).abs() / half));
        mesh.colored_vertex(pos2(at, bar.min.y), c);
        mesh.colored_vertex(pos2(at, bar.max.y), c);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    painter.add(mesh);
}

/// Shows `add` in a box whose height eases to the height of its content, so parts slide and fade in and out.
fn smooth(ui: &mut Ui, id: Id, add: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let target: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let h = ctx.animate_value_with_time(id.with("h"), target, 0.22);
    let w = ui.available_width();
    let min = ui.cursor().min;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(min, vec2(w, 4000.0))).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(Rect::from_min_size(min, vec2(w, h)).intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    if target > 0.0 {
        child.multiply_opacity((h / target).clamp(0.0, 1.0));
    }
    add(&mut child);
    let content = child.min_rect().height();
    if (content - target).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(id, content));
        ctx.request_repaint();
    }
    ui.allocate_exact_size(vec2(w, h), Sense::hover());
}

/// At most five rows: the files that download now, then the latest finished ones. Each row has the name, a bar, the size and the
/// speed. Rows keep the order the files started in, so they do not jump between frames.
fn downloads(ui: &mut Ui, t: &Theme, id: Id, p: &Progress) {
    let slots = p.downloads.len().max(p.items.len()).clamp(1, 5);
    let mut rows: Vec<usize> = (0..p.downloads.len()).filter(|&i| p.downloads[i].pct < 100).take(slots).collect();
    let room = slots - rows.len();
    rows.extend((0..p.downloads.len()).rev().filter(|&i| p.downloads[i].pct == 100).take(room));
    rows.sort_unstable();
    let time = ui.input(|i| i.time);
    for i in 0..slots {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let Some(b) = rows.get(i).map(|&k| &p.downloads[k]) else { continue };
        let done = b.pct == 100;
        let painter = ui.painter();
        let mid = rect.center().y;
        mark(ui.ctx(), painter, t, id.with(("file", &b.name)), pos2(rect.min.x + 8.0, mid), if done { State::Done } else { State::Active }, time);
        let name = b.name.trim_end_matches("-x86_64").trim_end_matches("-any");
        let color = if done { t.subtle } else { t.text };
        let bar_x = rect.min.x + rect.width() * 0.38;
        let g = fit(painter, name, W::Mono, 12.0, color, bar_x - rect.min.x - 38.0);
        painter.galley(pos2(rect.min.x + 26.0, mid - g.size().y / 2.0), g, color);
        if !done && b.rate > 0 {
            parts::text(painter, pos2(rect.max.x, mid), Align2::RIGHT_CENTER, &format!("{}/s", format::size(b.rate)), W::Mono, 11.5, t.subtle);
        }
        let size = match b.size() {
            Some(s) if !done => format!("{} / {}", format::size(b.done), format::size(s)),
            _ => format::size(b.done),
        };
        let size_x = rect.max.x - 84.0;
        parts::text(painter, pos2(size_x, mid), Align2::RIGHT_CENTER, &size, W::Mono, 11.5, t.muted);
        let bar = Rect::from_min_max(pos2(bar_x, mid - 2.0), pos2(size_x - 146.0, mid + 2.0));
        painter.rect_filled(bar, CornerRadius::same(2), t.hl_low);
        let part = ui.ctx().animate_value_with_time(id.with(("bar", &b.name)), b.pct as f32 / 100.0, 0.2);
        let fill = Rect::from_min_max(bar.min, pos2(bar.min.x + bar.width() * part, bar.max.y));
        painter.rect_filled(fill, CornerRadius::same(2), if done { t.foam } else { t.iris });
    }
}

/// The state at the start of a row: a spinner that turns into a check.
fn mark(ctx: &egui::Context, painter: &egui::Painter, t: &Theme, id: Id, c: Pos2, state: State, time: f64) {
    let k = ctx.animate_bool_with_time(id, state == State::Done, 0.3);
    match state {
        State::Done => check(painter, c, 13.0 + 5.0 * bump(k), k, Stroke::new(1.8, t.foam)),
        State::Active => spinner(painter, time, c, 5.0, t.iris),
        State::Built => {
            painter.circle_filled(c, 3.0, t.gold);
        }
        State::Fetched | State::Waiting => {
            painter.circle_filled(c, 2.5, t.muted);
        }
    }
}

/// The packages in the order they build and install, newest at the bottom. The list rolls up as new ones start.
fn packages(ui: &mut Ui, t: &Theme, id: Id, log: &JobLog) {
    let p = &log.progress;
    let rows = p.items.len().min(5);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * ROW), Sense::hover());
    let first = p.started.len().saturating_sub(rows) as f32;
    let scroll = ui.ctx().animate_value_with_time(id.with("roll"), first, 0.25);
    let time = ui.input(|i| i.time);
    for (i, item) in p.started.iter().map(|&k| &p.items[k]).enumerate().skip(scroll as usize).take(rows + 1) {
        let at = i as f32 - scroll;
        let mid = rect.min.y + (at + 0.5) * ROW;
        let mut painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if scroll > 0.0 {
            // Rows fade as they roll out at the top.
            painter.multiply_opacity(((at + 1.0) / 2.5).clamp(0.0, 1.0));
        }
        let now = item.state == State::Active;
        let color = if now { t.text } else { t.subtle };
        mark(ui.ctx(), &painter, t, id.with(("package", i)), pos2(rect.min.x + 8.0, mid), item.state, time);
        let g = fit(&painter, &item.name, if now { W::MonoMedium } else { W::Mono }, 12.0, color, rect.width() * 0.45);
        painter.galley(pos2(rect.min.x + 26.0, mid - g.size().y / 2.0), g, color);
        let Some((old, new)) = log.versions.get(&item.name) else { continue };
        let part = |color: Color32| TextFormat { font_id: font(W::Mono, 11.5), color, ..Default::default() };
        let mut job = LayoutJob::default();
        if !old.is_empty() {
            job.append(&format!("{old} → "), 0.0, part(t.muted));
        }
        job.append(new, 0.0, part(color));
        job.wrap = TextWrapping::truncate_at_width(rect.width() * 0.48);
        let g = painter.layout_job(job);
        painter.galley(pos2(rect.max.x - g.size().x, mid - g.size().y / 2.0), g, color);
    }
}

/// One tile per package, filled from the left. A tile pops when its package is done. Hover shows its name.
fn tiles(ui: &mut Ui, t: &Theme, id: Id, p: &Progress, failed: bool, since_done: Option<f32>) {
    let w = ui.available_width();
    let n = p.items.len();
    // The biggest tile that fits all packages in about five rows.
    let (size, gap) = [(14.0, 4.0), (11.0, 3.0), (8.0, 3.0), (6.0, 2.0), (4.0, 1.0)]
        .into_iter()
        .find(|(s, g)| {
            let per = ((w + g) / (s + g)).floor().max(1.0) as usize;
            n.div_ceil(per) as f32 * (s + g) <= 100.0
        })
        .unwrap_or((4.0, 1.0));
    let rows = n.div_ceil(((w + gap) / (size + gap)).floor().max(1.0) as usize);
    // Tiles widen until the rows reach the right edge.
    let per = n.div_ceil(rows);
    let cell = vec2(((w + gap) / per as f32).min(36.0), size + gap);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, rows as f32 * cell.y - gap), Sense::hover());
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    // Done tiles first, so the grid fills from the left like a bar.
    let rank = |s: State| match s {
        State::Done => 0,
        State::Active => 1,
        State::Built => 2,
        State::Fetched => 3,
        State::Waiting => 4,
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| rank(p.items[i].state));
    let round = CornerRadius::same((size / 4.0).round() as u8);
    for (i, item) in order.iter().map(|&k| &p.items[k]).enumerate() {
        let k = ui.ctx().animate_bool_with_time(id.with(("tile", i)), item.state == State::Done, 0.35);
        // After a good end a wave runs over the tiles from left to right.
        let wave = since_done.map_or(0.0, |s| bump(phase(s, 0.1 + 0.6 * (i % per) as f32 / per as f32, 0.3)));
        let at = rect.min + vec2((i % per) as f32 * cell.x, (i / per) as f32 * cell.y - 3.0 * wave);
        let r = Rect::from_min_size(at, cell - vec2(gap, gap)).expand(gap * 0.5 * bump(k));
        let c = match item.state {
            State::Waiting => t.hl_med,
            State::Fetched => Theme::tint(t.iris, 0.38),
            State::Active if failed => t.love,
            State::Active => Theme::tint(t.iris, 0.55 + 0.45 * ((time * 4.0).sin() * 0.5 + 0.5)),
            State::Built => t.gold,
            State::Done => t.foam.lerp_to_gamma(t.text, 0.6 * bump(k).max(wave)),
        };
        painter.rect_filled(r, round, c);
    }
    if let Some(pos) = resp.hover_pos() {
        let i = hit(pos, rect, cell, gap, per);
        if let Some(item) = i.and_then(|i| order.get(i)).map(|&k| &p.items[k]) {
            let state = match item.state {
                State::Waiting => "waiting",
                State::Fetched => "downloaded",
                State::Active if failed => "failed",
                State::Active if p.stage == Stage::Build => "building",
                State::Active => "now",
                State::Built => "built, waits for install",
                State::Done => "done",
            };
            resp.on_hover_cursor(CursorIcon::Default).on_hover_text(format!("{} · {state}", item.name));
        }
    }
}

fn hit(pos: Pos2, rect: Rect, cell: Vec2, gap: f32, per: usize) -> Option<usize> {
    let d = pos - rect.min;
    let (col, row) = ((d.x / cell.x) as usize, (d.y / cell.y) as usize);
    let inside = d.x % cell.x <= cell.x - gap && d.y % cell.y <= cell.y - gap;
    (col < per && inside).then_some(row * per + col)
}

fn output(ui: &mut Ui, t: &Theme, lines: &[String]) {
    Frame::NONE.fill(t.base).corner_radius(8).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // show_rows counts this spacing per row, so it must match the rows.
        ui.spacing_mut().item_spacing.y = 0.0;
        let row = 16.0;
        ScrollArea::vertical().max_height(row * 11.0).stick_to_bottom(true).auto_shrink([false, true]).show_rows(ui, row, lines.len(), |ui, range| {
            for l in &lines[range] {
                let c = if l.starts_with("error") { t.love } else if l.starts_with("warning") { t.gold } else { t.subtle };
                ui.allocate_ui_with_layout(vec2(ui.available_width(), row), Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(l).font(font(W::Mono, 11.5)).color(c)).truncate());
                });
            }
        });
    });
}

/// The folded job: a small card in the corner. A click opens it again.
fn corner(ctx: &egui::Context, t: &Theme, log: &mut JobLog) {
    let area = egui::Area::new(Id::unique("upkeep-progress-corner"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0))
        .sense(Sense::click())
        .show(ctx, |ui| {
            Frame::NONE.fill(t.overlay).corner_radius(10).inner_margin(Margin::same(14)).shadow(t.shadow()).show(ui, |ui| {
                ui.set_width(320.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    spinner(ui.painter(), ui.input(|i| i.time), r.center(), 6.0, t.iris);
                    ui.label(RichText::new(&log.title).font(font(W::SemiBold, 13.0)).color(t.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(elapsed(log)).font(font(W::Mono, 11.5)).color(t.muted));
                    });
                });
                let p = &log.progress;
                let sub = match p.items.len() {
                    0 => p.stage.doing().to_string(),
                    n => format!("{} · {} of {n}", p.stage.doing(), p.done()),
                };
                ui.label(RichText::new(sub).font(font(W::Medium, 12.0)).color(t.subtle));
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), t.hl_low);
                let fill = Rect::from_min_max(bar.min, pos2(bar.min.x + bar.width() * p.fraction(), bar.max.y));
                ui.painter().rect_filled(fill, CornerRadius::same(2), t.iris);
            });
        });
    let resp = area.response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Show progress");
    if resp.clicked() {
        log.hidden = false;
    }
}
