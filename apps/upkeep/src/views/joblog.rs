//! The progress of a background job: its stages, one tile per package, and the raw output on request.
//! It can fold into a small card in the corner. After a failure it stays open with the output, until the person closes it.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    Ui, pos2, vec2,
};

use super::packages::spinner;
use crate::app::{App, JobLog, Run};
use crate::progress::{Progress, Stage, State};
use crate::format;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const WIDTH: f32 = 600.0;

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let since = match &app.run {
        Run::Background { since, .. } => Some(*since),
        _ => None,
    };
    let Some(log) = &mut app.log else { return };
    if log.ok.is_none() || log.finished.is_some() {
        ctx.request_repaint_after(Duration::from_millis(33));
    }
    let elapsed = since.map(|s| clock(s.elapsed().as_secs()));
    let mut close = false;
    let mut copy = false;
    if log.hidden && log.ok.is_none() {
        corner(ctx, t, log, elapsed.as_deref());
        return;
    }
    // The top stays put while parts below come and go, so the dialog grows down instead of jumping.
    let top = (ctx.content_rect().height() * 0.5 - 240.0).max(24.0);
    let id = Id::unique("upkeep-progress");
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top)))
        .backdrop_color(t.shade(110))
        .frame(Frame::NONE.fill(t.surface).corner_radius(14).inner_margin(Margin::same(24)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(layout::dialog_width(ctx, WIDTH));
            ui.spacing_mut().item_spacing.y = 0.0;
            head(ui, t, log, elapsed.as_deref(), &mut close);
            ui.add_space(22.0);
            stepper(ui, t, &log.progress, log.ok == Some(false));
            ui.add_space(22.0);
            count(ui, t, &log.progress, log.ok == Some(false));
            smooth(ui, id.with("body"), |ui| {
                if !log.progress.items.is_empty() {
                    ui.add_space(16.0);
                    tiles(ui, t, &log.progress);
                }
                if log.progress.downloading() && log.ok.is_none() {
                    ui.add_space(14.0);
                    downloads(ui, t, &log.progress);
                }
            });
            ui.add_space(16.0);
            let failed = log.ok == Some(false);
            ui.horizontal(|ui| {
                if !failed && parts::button(ui, t, if log.details { "Hide output" } else { "Show output" }, Btn::Ghost, None, None).clicked() {
                    log.details = !log.details;
                }
                if failed {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if parts::button(ui, t, "Close", Btn::Secondary, None, Some("Esc")).clicked() {
                            close = true;
                        }
                        if parts::button(ui, t, "Copy output", Btn::Ghost, Some(Icon::Copy), None).clicked() {
                            copy = true;
                        }
                    });
                }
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
}

fn clock(s: u64) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

fn head(ui: &mut Ui, t: &Theme, log: &mut JobLog, elapsed: Option<&str>, close: &mut bool) {
    let p = &log.progress;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(&log.title).font(font(W::SemiBold, 17.0)).color(t.text));
            let sub = match log.ok {
                Some(false) => "The output below shows why.".to_string(),
                _ if p.complete => "Done.".to_string(),
                _ if p.now.is_empty() => format!("{}…", p.stage.doing()),
                _ => format!("{} · {}", p.stage.doing(), p.now),
            };
            ui.add(egui::Label::new(RichText::new(sub).font(font(W::Medium, 12.5)).color(t.subtle)).truncate());
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if log.ok.is_none() {
                if parts::icon_button(ui, t, Icon::Minus, false).on_hover_text("Hide. The job keeps running").clicked() {
                    log.hidden = true;
                }
                if let Some(e) = elapsed {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).font(font(W::Mono, 12.0)).color(t.muted));
                }
            } else if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Close").clicked() {
                *close = true;
            }
        });
    });
}

/// The stages as dots on a line. Done ones carry a check, the running one spins.
fn stepper(ui: &mut Ui, t: &Theme, p: &Progress, failed: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let painter = ui.painter();
    let n = p.stages.len();
    let r = 11.0;
    let y = rect.min.y + r;
    let x = |i: usize| rect.min.x + 28.0 + (rect.width() - 56.0) * i as f32 / (n - 1).max(1) as f32;
    let cur = if p.complete { n } else { p.stages.iter().position(|s| *s == p.stage).unwrap_or(0) };
    let inside = (p.fraction() * n as f32 - cur as f32).clamp(0.0, 1.0);
    let time = ui.input(|i| i.time);
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (pos2(x(i) + r + 4.0, y), pos2(x(i + 1) - r - 4.0, y));
        painter.line_segment([a, b], Stroke::new(2.0, t.hl_med));
        let fill = if i < cur {
            1.0
        } else if i == cur {
            inside
        } else {
            0.0
        };
        if fill > 0.0 {
            painter.line_segment([a, a + (b - a) * fill], Stroke::new(2.0, t.iris));
        }
    }
    for (i, s) in p.stages.iter().enumerate() {
        let c = pos2(x(i), y);
        let label_c = if i < cur {
            painter.circle_filled(c, r, t.iris);
            parts::icon(painter, c, Icon::Check, 12.0, t.surface);
            t.subtle
        } else if i == cur && failed {
            painter.circle_filled(c, r, t.love);
            parts::icon(painter, c, Icon::X, 11.0, t.surface);
            t.love
        } else if i == cur {
            let pulse = (time * 2.4).sin() as f32 * 0.5 + 0.5;
            painter.circle_filled(c, r + 3.0 + pulse * 2.0, Theme::tint(t.iris, 0.10 + 0.08 * pulse));
            painter.circle_filled(c, r, t.surface);
            spinner(painter, time, c, r - 1.0, t.iris);
            painter.circle_filled(c, 3.0, t.iris);
            t.text
        } else {
            painter.circle_filled(c, r, t.hl_low);
            painter.circle_filled(c, 2.5, t.muted);
            t.muted
        };
        let w = if i == cur { W::SemiBold } else { W::Medium };
        parts::text(painter, pos2(c.x, rect.max.y), Align2::CENTER_BOTTOM, s.label(), w, 11.5, label_c);
    }
}

/// The big number: packages done of all, and the bar for the whole job.
fn count(ui: &mut Ui, t: &Theme, p: &Progress, failed: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let painter = ui.painter();
    let frac = ui.ctx().animate_value_with_time(Id::unique("upkeep-progress-frac"), p.fraction(), 0.4);
    let total = p.items.len();
    let left = rect.left_bottom() + vec2(0.0, -12.0);
    let dl = p.total.as_ref().or(p.downloads.last().filter(|_| p.downloads.len() == 1)).filter(|_| p.stage == Stage::Download);
    if let Some(b) = dl {
        let big = parts::text(painter, left, Align2::LEFT_BOTTOM, &format::size(b.done), W::Bold, 26.0, t.text);
        let mut of = b.size().map(|s| format!("of {}", format::size(s))).unwrap_or_default();
        if b.rate > 0 {
            of.push_str(&format!(" · {}/s", format::size(b.rate)));
        }
        if let Some(e) = b.eta.filter(|e| *e > 0) {
            of.push_str(&format!(" · {} left", clock(e as u64)));
        }
        parts::text(painter, pos2(big.max.x + 8.0, big.max.y - 4.0), Align2::LEFT_BOTTOM, &of, W::Medium, 13.0, t.muted);
    } else if total > 0 {
        let big = parts::text(painter, left, Align2::LEFT_BOTTOM, &p.done().to_string(), W::Bold, 26.0, t.text);
        let of = format!("of {total} {}", if total == 1 { "package" } else { "packages" });
        parts::text(painter, pos2(big.max.x + 8.0, big.max.y - 4.0), Align2::LEFT_BOTTOM, &of, W::Medium, 13.0, t.muted);
    } else if let Some((k, n)) = p.step {
        parts::text(painter, left, Align2::LEFT_BOTTOM, &format!("Step {k} of {n}"), W::SemiBold, 15.0, t.text);
    }
    let pct = format!("{}%", (frac * 100.0).round() as u32);
    parts::text(painter, rect.right_bottom() + vec2(0.0, -12.0), Align2::RIGHT_BOTTOM, &pct, W::SemiBold, 14.0, t.subtle);
    let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 6.0), rect.max);
    painter.rect_filled(bar, CornerRadius::same(3), t.hl_low);
    let fill = Rect::from_min_max(bar.min, pos2(bar.min.x + bar.width() * frac.clamp(0.0, 1.0), bar.max.y));
    painter.rect_filled(fill, CornerRadius::same(3), if failed { t.love } else { t.iris });
    if !failed {
        // A soft light runs over the filled part, so a long step still looks alive.
        let time = ui.input(|i| i.time) as f32;
        let w = fill.width();
        if w > 40.0 {
            let at = fill.min.x + (time * 0.6).fract() * (w + 60.0) - 30.0;
            let glow = Rect::from_min_max(pos2((at - 30.0).max(fill.min.x), bar.min.y), pos2((at + 30.0).min(fill.max.x), bar.max.y));
            if glow.width() > 0.0 {
                painter.rect_filled(glow, CornerRadius::same(3), Color32::from_white_alpha(28));
            }
        }
    }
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

/// At most five rows: the files that download now, then the latest finished ones. Each row has the name, a bar, the size, the speed and the
/// percent. Rows keep the order the files started in, so they do not jump between frames.
fn downloads(ui: &mut Ui, t: &Theme, p: &Progress) {
    let slots = p.downloads.len().clamp(1, 5);
    let mut rows: Vec<usize> = (0..p.downloads.len()).filter(|&i| p.downloads[i].pct < 100).take(slots).collect();
    let room = slots - rows.len();
    rows.extend((0..p.downloads.len()).rev().filter(|&i| p.downloads[i].pct == 100).take(room));
    rows.sort_unstable();
    for i in 0..slots {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let Some(b) = rows.get(i).map(|&k| &p.downloads[k]) else { continue };
        let done = b.pct == 100;
        let painter = ui.painter();
        let mid = rect.center().y;
        let name = b.name.trim_end_matches("-x86_64").trim_end_matches("-any");
        let name_w = rect.width() * 0.36;
        let color = if done { t.muted } else { t.text };
        let mut job = egui::text::LayoutJob::single_section(name.to_string(), egui::TextFormat { font_id: font(W::Mono, 12.0), color, ..Default::default() });
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 12.0);
        let g = painter.layout_job(job);
        painter.galley(pos2(rect.min.x, mid - g.size().y / 2.0), g, color);
        parts::text(painter, pos2(rect.max.x, mid), Align2::RIGHT_CENTER, &format!("{}%", b.pct), W::MonoMedium, 11.5, t.subtle);
        let speed_x = rect.max.x - 46.0;
        if !done && b.rate > 0 {
            parts::text(painter, pos2(speed_x, mid), Align2::RIGHT_CENTER, &format!("{}/s", format::size(b.rate)), W::Mono, 11.5, t.subtle);
        }
        let size = match b.size() {
            Some(s) if !done => format!("{} / {}", format::size(b.done), format::size(s)),
            _ => format::size(b.done),
        };
        let size_x = speed_x - 84.0;
        parts::text(painter, pos2(size_x, mid), Align2::RIGHT_CENTER, &size, W::Mono, 11.5, t.muted);
        let bar = Rect::from_min_max(pos2(rect.min.x + name_w, mid - 2.0), pos2(size_x - 140.0, mid + 2.0));
        if bar.width() > 20.0 {
            painter.rect_filled(bar, CornerRadius::same(2), t.hl_low);
            let fill = Rect::from_min_max(bar.min, pos2(bar.min.x + bar.width() * b.pct as f32 / 100.0, bar.max.y));
            painter.rect_filled(fill, CornerRadius::same(2), if done { t.foam } else { t.iris });
        }
    }
}

/// One tile per package. Hover shows its name.
fn tiles(ui: &mut Ui, t: &Theme, p: &Progress) {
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
    let per = ((w + gap) / (size + gap)).floor().max(1.0) as usize;
    let rows = n.div_ceil(per);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, rows as f32 * (size + gap) - gap), Sense::hover());
    let painter = ui.painter();
    let time = ui.input(|i| i.time) as f32;
    // Done tiles first, so the grid fills from the left like a bar.
    let rank = |s: State| match s {
        State::Done => 0,
        State::Active => 1,
        State::Built => 2,
        State::Waiting => 3,
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| rank(p.items[i].state));
    let at = |i: usize| pos2(rect.min.x + (i % per) as f32 * (size + gap), rect.min.y + (i / per) as f32 * (size + gap));
    let round = CornerRadius::same((size / 4.0).round() as u8);
    for (i, item) in order.iter().map(|&k| &p.items[k]).enumerate() {
        let r = Rect::from_min_size(at(i), vec2(size, size));
        let c = match item.state {
            State::Waiting => t.hl_med,
            State::Active => Theme::tint(t.iris, 0.55 + 0.45 * ((time * 4.0).sin() * 0.5 + 0.5)),
            State::Built => t.gold,
            State::Done => t.foam,
        };
        painter.rect_filled(r, round, c);
    }
    if let Some(pos) = resp.hover_pos() {
        let i = hit(pos, rect, size, gap, per);
        if let Some(item) = i.and_then(|i| order.get(i)).map(|&k| &p.items[k]) {
            let state = match item.state {
                State::Waiting => "waiting",
                State::Active if p.stage == Stage::Build => "building",
                State::Active => "now",
                State::Built => "built, waits for install",
                State::Done => "done",
            };
            resp.on_hover_cursor(CursorIcon::Default).on_hover_text(format!("{} · {state}", item.name));
        }
    }
    ui.add_space(10.0);
    legend(ui, t, p);
}

fn hit(pos: Pos2, rect: Rect, size: f32, gap: f32, per: usize) -> Option<usize> {
    let d = pos - rect.min;
    let (col, row) = ((d.x / (size + gap)) as usize, (d.y / (size + gap)) as usize);
    let inside = d.x % (size + gap) <= size && d.y % (size + gap) <= size;
    (col < per && inside).then_some(row * per + col)
}

fn legend(ui: &mut Ui, t: &Theme, p: &Progress) {
    let mut keys = vec![(t.foam, "Done"), (t.iris, "Now"), (t.hl_med, "Waiting")];
    if p.stages.contains(&Stage::Build) {
        keys.insert(1, (t.gold, "Built"));
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let painter = ui.painter();
    let mut x = rect.min.x;
    for (c, label) in keys {
        painter.rect_filled(Rect::from_center_size(pos2(x + 4.0, rect.center().y), vec2(8.0, 8.0)), CornerRadius::same(2), c);
        let r = parts::text(painter, pos2(x + 14.0, rect.center().y), Align2::LEFT_CENTER, label, W::Medium, 11.5, t.muted);
        x = r.max.x + 16.0;
    }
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
fn corner(ctx: &egui::Context, t: &Theme, log: &mut JobLog, elapsed: Option<&str>) {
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
                        if let Some(e) = elapsed {
                            ui.label(RichText::new(e).font(font(W::Mono, 11.5)).color(t.muted));
                        }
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
