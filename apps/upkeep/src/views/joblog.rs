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
use crate::progress::{Item, State};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const WIDTH: f32 = 600.0;
const ROW: f32 = 28.0;
const ROWS: usize = 8;
const MAX_ROWS: f32 = 12.0;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let waits = app.password.is_some();
    let Some(log) = &mut app.log else { return };
    roll(ctx, log);
    let since_done = done_for(log);
    if log.ok.is_none() || log.finished.is_some() && since_done.is_none_or(|s| s < 1.5) {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    let mut close = false;
    let mut copy = false;
    let mut act = None;
    if log.hidden && log.ok.is_none() {
        corner(ctx, t, log, waits);
        return;
    }
    // The top stays put while parts below come and go, so the dialog grows down instead of jumping.
    let top = (ctx.content_rect().height() * 0.5 - 220.0).max(24.0);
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
            head(ui, t, log, since_done, &mut close);
            ui.add_space(18.0);
            bar(ui, t, log, failed, since_done);
            ui.add_space(10.0);
            status(ui, t, log, waits);
            smooth(ui, id.with("body"), |ui| {
                if log.progress.items.len() > 1 && !log.details && !failed {
                    ui.add_space(18.0);
                    packages(ui, t, run, log);
                }
            });
            let left = steps::after(&log.after);
            if since_done.is_some() && !left.is_empty() {
                ui.add_space(18.0);
                act = steps::show(ui, t, &left);
            }
            smooth(ui, id.with("output"), |ui| {
                if log.details || failed {
                    ui.add_space(16.0);
                    output(ui, t, &log.lines);
                }
            });
            ui.add_space(16.0);
            let (mut foot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            foot.min.x -= 12.0;
            {
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(Layout::left_to_right(Align::Center)));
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
            }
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

const ROLL: f32 = 0.45;

fn roll(ctx: &egui::Context, log: &mut JobLog) {
    let speed = if log.progress.complete { 9.0 } else { 4.0 };
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let goal = log.progress.fraction();
    log.shown += (goal - log.shown).max(0.0) * (1.0 - (-speed * dt).exp());
    if done_for(log).is_some() {
        log.shown = 1.0;
    }
}

fn done_for(log: &JobLog) -> Option<f32> {
    let since = log.finished?.elapsed().as_secs_f32() - ROLL;
    (since >= 0.0).then_some(since)
}

fn elapsed(log: &JobLog) -> String {
    let s = log.took.unwrap_or_else(|| log.started.elapsed()).as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// 0 to 1 while `s` runs from `from` to `from + len`.
fn phase(s: f32, from: f32, len: f32) -> f32 {
    ((s - from) / len).clamp(0.0, 1.0)
}

/// Up and back down again over 0 to 1.
fn bump(k: f32) -> f32 {
    (k * std::f32::consts::PI).sin().max(0.0)
}

fn head(ui: &mut Ui, t: &Theme, log: &mut JobLog, since_done: Option<f32>, close: &mut bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    if log.ok.is_none() {
        if parts::icon_button(&mut side, t, Icon::Minus, false).on_hover_text("Hide. The job keeps running").clicked() {
            log.hidden = true;
        }
        side.add_space(6.0);
        side.label(RichText::new(elapsed(log)).font(font(W::Mono, 12.0)).color(t.muted));
    } else if parts::icon_button(&mut side, t, Icon::X, false).on_hover_text("Close").clicked() {
        *close = true;
    }
    let room = side.min_rect().min.x - rect.min.x - 12.0;
    let painter = ui.painter();
    let mut title = log.title.clone();
    let mut x = rect.min.x;
    if let Some(s) = since_done {
        let c = pos2(rect.min.x + 13.0, rect.center().y);
        let ring = easing::cubic_out(phase(s, 0.1, 0.7));
        painter.circle_stroke(c, 13.0 + 14.0 * ring, Stroke::new(2.0, Theme::tint(t.foam, 0.6 * (1.0 - ring))));
        painter.circle_filled(c, 6.5 * (easing::back_out(phase(s, 0.0, 0.4)) + easing::cubic_out(phase(s, 0.0, 0.4))), t.foam);
        check(painter, c, 15.0, phase(s, 0.18, 0.26), Stroke::new(2.0, t.on_accent(t.foam)));
        x += 38.0 * easing::cubic_out(phase(s, 0.0, 0.3));
        title = match log.progress.items.as_slice() {
            [] => "Nothing to do".into(),
            [i] => format!("{} {}", i.name, log.job.did()),
            all => format!("{} packages {}", all.len(), log.job.did()),
        };
    }
    let g = fit(painter, &title, W::SemiBold, 18.0, t.text, rect.min.x + room - x);
    painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, t.text);
}

fn bar(ui: &mut Ui, t: &Theme, log: &JobLog, failed: bool, since_done: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let painter = ui.painter();
    let round = CornerRadius::same(4);
    painter.rect_filled(rect, round, t.hl_med.gamma_multiply(0.6));
    let k = since_done.map_or(0.0, |s| phase(s, 0.0, 0.35));
    let color = if failed { t.love } else { t.iris.lerp_to_gamma(t.foam, k) };
    let fill = Rect::from_min_size(rect.min, vec2((rect.width() * log.shown).max(rect.height()), rect.height()));
    painter.rect_filled(fill, round, color);
    if let Some(s) = since_done {
        light(painter, fill, rect.min.x + phase(s, 0.1, 0.7) * (rect.width() + 160.0) - 80.0, 80.0, color, t.text, 0.7);
    } else if log.ok.is_none() {
        // A soft light runs over the filled part, so a long step still looks alive.
        let time = ui.input(|i| i.time) as f32;
        light(painter, fill, fill.min.x + (time * 0.5).fract() * (fill.width() + 160.0) - 80.0, 80.0, color, t.text, 0.35);
    }
}

fn status(ui: &mut Ui, t: &Theme, log: &JobLog, waits: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let painter = ui.painter();
    let mut room = rect.width();
    if log.ok != Some(true) {
        let pct = format!("{}%", (log.shown * 100.0).floor() as u32);
        let r = parts::text(painter, rect.right_center(), Align2::RIGHT_CENTER, &pct, W::SemiBold, 13.0, t.text);
        room -= r.width() + 16.0;
    }
    let text = match log.ok {
        Some(true) => format!("Took {}", elapsed(log)),
        Some(false) => match log.progress.items.iter().find(|i| i.state.active()) {
            Some(i) if log.progress.items.len() > 1 => format!("Stopped at {}. The output shows why", i.name),
            _ => "The output shows why".into(),
        },
        None if waits => "Waiting for your password".into(),
        None => log.progress.status(),
    };
    let g = fit(painter, &text, W::Medium, 13.0, t.subtle, room);
    painter.galley(pos2(rect.min.x, rect.center().y - g.size().y / 2.0), g, t.subtle);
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

fn packages(ui: &mut Ui, t: &Theme, id: Id, log: &mut JobLog) {
    let n = log.progress.items.len();
    let most = if n <= ROWS { 1 } else if n <= 2 * ROWS { 2 } else { 3 };
    let cols = most.min((ui.available_width() / 170.0) as usize).max(1);
    let fits = ((ui.ctx().content_rect().height() - 430.0) / ROW).clamp(3.0, MAX_ROWS) as usize;
    seat(&mut log.board, &log.progress.items, fits * cols);
    let time = ui.input(|i| i.time) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), log.board.len().div_ceil(cols) as f32 * ROW), Sense::hover());
    let cell = rect.width() / cols as f32;
    for (i, item) in log.board.iter().filter_map(|name| log.progress.items.iter().find(|i| i.name == *name)).enumerate() {
        let (row, col) = (i / cols, i % cols);
        let gap = if col + 1 < cols { 16.0 } else { 0.0 };
        let r = Rect::from_min_size(rect.min + vec2(col as f32 * cell, row as f32 * ROW), vec2(cell - gap, ROW));
        package(ui, t, id, r, item, log.versions.get(&item.name).filter(|_| cols == 1), time);
    }
    if n > log.board.len() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let more = format!("and {} more", n - log.board.len());
        parts::text(ui.painter(), rect.left_center() + vec2(24.0, 0.0), Align2::LEFT_CENTER, &more, W::Medium, 13.0, t.muted);
    }
}

fn seat(board: &mut Vec<String>, items: &[Item], room: usize) {
    if items.len() <= room {
        *board = items.iter().map(|i| i.name.clone()).collect();
        return;
    }
    board.truncate(room);
    let find = |name: &String| items.iter().find(|i| i.name == *name);
    let missing: Vec<&Item> = items.iter().filter(|i| !board.contains(&i.name)).collect();
    let free = room - board.len();
    board.extend(missing.iter().take(free).map(|i| i.name.clone()));
    for new in missing.iter().skip(free).filter(|i| i.state.active()) {
        let oldest = board.iter().enumerate().filter_map(|(at, name)| find(name).map(|i| (at, i))).filter(|(_, i)| !i.state.active()).min_by_key(|(_, i)| i.since);
        if let Some((at, _)) = oldest {
            board[at] = new.name.clone();
        }
    }
}

fn package(ui: &Ui, t: &Theme, id: Id, rect: Rect, item: &Item, version: Option<&(String, String)>, time: f32) {
    let painter = ui.painter();
    let mid = rect.center().y;
    ring(ui.ctx(), painter, t, id.with(("ring", &item.name)), pos2(rect.min.x + 7.0, mid), item, time);
    let on = ui.ctx().animate_bool_with_time(id.with(("on", &item.name)), item.state != State::Waiting, 0.3);
    let now = ui.ctx().animate_bool_with_time(id.with(("now", &item.name)), item.state.active(), 0.3);
    let color = t.muted.lerp_to_gamma(t.subtle, on).lerp_to_gamma(t.text, now);
    let x = rect.min.x + 24.0;
    let room = rect.max.x - x;
    let g = fit(painter, &item.name, W::Medium, 13.0, color, if version.is_some() { room * 0.46 } else { room });
    painter.galley(pos2(x, mid - g.size().y / 2.0), g, color);
    let Some((old, new)) = version else { return };
    let part = |color: Color32| TextFormat { font_id: font(W::Mono, 11.5), color, ..Default::default() };
    let mut job = LayoutJob::default();
    if !old.is_empty() {
        job.append(&format!("{old} → "), 0.0, part(t.muted));
    }
    job.append(new, 0.0, part(color));
    job.wrap = TextWrapping::truncate_at_width(room * 0.5);
    let g = painter.layout_job(job);
    painter.galley(pos2(rect.max.x - g.size().x, mid - g.size().y / 2.0), g, color);
}

fn ring(ctx: &egui::Context, painter: &egui::Painter, t: &Theme, id: Id, c: Pos2, item: &Item, time: f32) {
    let part = ctx.animate_value_with_time(id, item.fraction(), 0.35);
    let k = ctx.animate_bool_with_time(id.with("done"), item.state == State::Done && part > 0.98, 0.3);
    if k < 1.0 {
        let fade = 1.0 - k;
        let track = if item.state.active() { Theme::tint(t.iris, 0.22 + 0.16 * ((time * 4.0).sin() * 0.5 + 0.5)) } else { t.hl_med };
        painter.circle_stroke(c, 5.5, Stroke::new(2.0, track.gamma_multiply(fade)));
        if part > 0.01 {
            let n = (part * 32.0).ceil() as usize;
            let at = |i: usize| c + 5.5 * Vec2::angled(std::f32::consts::TAU * (part * i as f32 / n as f32 - 0.25));
            painter.add(egui::Shape::line((0..=n).map(at).collect(), Stroke::new(2.0, t.iris.gamma_multiply(fade))));
        }
    }
    check(painter, c, 14.0 + 5.0 * bump(k), k, Stroke::new(1.8, t.foam));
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
fn corner(ctx: &egui::Context, t: &Theme, log: &mut JobLog, waits: bool) {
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
                bar(ui, t, log, false, None);
                status(ui, t, log, waits);
            });
        });
    let resp = area.response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Show progress");
    if resp.clicked() {
        log.hidden = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_always_shows_what_runs() {
        let mut items: Vec<Item> = ["a", "b", "c", "d"].iter().map(|n| Item::new(n, n, false)).collect();
        let mut board = Vec::new();
        seat(&mut board, &items, 2);
        assert_eq!(board, ["a", "b"]);
        items[0].state = State::Installing;
        items[3].state = State::Installing;
        seat(&mut board, &items, 2);
        assert_eq!(board, ["a", "d"]);
    }
}
