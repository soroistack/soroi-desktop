use eframe::egui::{
    self, Align2, CornerRadius, Id, Key, KeyboardShortcut, Margin, Modifiers, Rect, RichText, ScrollArea, Sense,
    TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::{find, state_color};
use std::sync::Arc;

use crate::app::App;
use crate::format;
use crate::model::{Column, Kind, Task};
use crate::store::Usage;
use crate::theme::parts;
use crate::theme::{Theme, W, font};

const MAX_W: f32 = 860.0;
/// The height of one worktree row in the header.
const ROW: f32 = 18.0;

pub fn reply_id(id: u64) -> Id {
    Id::unique(("dispatch-reply", id))
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, id: u64) {
    app.read_worktrees(id);
    let Some(task) = app.task(id).cloned() else { return };
    let full = ui.available_rect_before_wrap();
    ui.allocate_rect(full, Sense::hover());
    let w = full.width().min(MAX_W);
    let rect = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.min.y), vec2(w, full.height()));

    // Each worktree path gets its own row under the info line.
    let head = Rect::from_min_size(rect.min, vec2(w, 58.0 + ROW * task.worktrees.len() as f32));
    let login = app.account_of(&task).shown().to_string();
    let (at, title) = header(ui, t, &task, app.working(id), &login, head);
    ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(at, title.size())), |ui| {
        ui.add(egui::Label::new(title).selectable(true));
    });

    let bottom_h = if task.ask.is_some() { 280.0 } else { 126.0 };
    let log = Rect::from_min_max(pos2(rect.min.x, head.max.y + 8.0), pos2(rect.max.x, rect.max.y - bottom_h - 10.0));
    ui.scope_builder(UiBuilder::new().max_rect(log), |ui| transcript(ui, t, &task, app));

    // Read before the reply box. A click on the picker takes the cursor from the box in this frame,
    // and the picker must still be there to take the click.
    let menu = app.skill_menu(ui.ctx());
    let bottom = Rect::from_min_max(pos2(rect.min.x, rect.max.y - bottom_h), rect.max);
    let reply = ui
        .scope_builder(UiBuilder::new().max_rect(bottom), |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if task.ask.is_some() {
                ask_panel(ui, t, &task);
            }
            let r = reply_box(ui, t, app, &task);
            let usage = app.usage(&app.account_of(&task).name);
            status(ui, t, &task, usage);
            r
        })
        .inner;
    if let Some(menu) = menu {
        super::skills::show(ui.ctx(), t, app, menu, reply, true);
    }
}

/// Draws the header around the title. Gives the title's place and text, so it can be shown as a
/// selectable label.
fn header(
    ui: &Ui,
    t: &Theme,
    task: &Task,
    running: bool,
    login: &str,
    r: Rect,
) -> (egui::Pos2, Arc<egui::Galley>) {
    let p = ui.painter();
    let title = parts::wrapped(p, &task.title, W::Bold, 20.0, t.text, r.width() - 140.0, 1);
    let label = if task.column == Column::NeedsYou { task.need.label() } else { task.column.label() };
    let tr = parts::tag(p, t, pos2(r.max.x - 2.0 - tag_w(p, label), r.min.y + 13.0), label, state_color(t, task));
    if running {
        let dot = pos2(tr.min.x - 12.0, tr.center().y);
        p.circle_filled(dot, 3.5, state_color(t, task));
        super::board::working(p, ui.input(|i| i.time) as f32, dot, Rect::NOTHING, state_color(t, task));
    }
    let y = r.min.y + title.size().y + 14.0;
    let p = &p.with_clip_rect(Rect::from_min_max(pos2(r.min.x, y - 10.0), r.max));
    // The folder the chat started in matters only when it has no worktree.
    let mut x = r.min.x;
    if task.worktrees.is_empty() {
        parts::folder(p, pos2(r.min.x + 6.0, y), 12.0, t.muted);
        let cwd = format::tilde(&task.cwd);
        let fr = parts::text(p, pos2(r.min.x + 18.0, y), Align2::LEFT_CENTER, &cwd, W::MonoMedium, 11.0, t.muted);
        x = fr.max.x + 14.0;
    }
    for (i, w) in task.worktrees.iter().enumerate() {
        let wy = y + ROW * (i + 1) as f32;
        parts::folder(p, pos2(r.min.x + 6.0, wy), 12.0, t.muted);
        let path = format::tilde(std::path::Path::new(w));
        let g = parts::cut(p, &path, W::MonoMedium, 11.0, t.muted, r.width() - 18.0);
        p.galley(pos2(r.min.x + 18.0, wy - g.size().y / 2.0), g, t.muted);
    }
    if !task.ticket.is_empty() {
        let tr = parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &task.ticket, W::MonoMedium, 11.0, t.foam);
        x = tr.max.x + 14.0;
    }
    if let Some(s) = &task.session {
        let short: String = s.chars().take(8).collect();
        let sr =
            parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &format!("session {short}"), W::MonoMedium, 11.0, t.muted);
        x = sr.max.x + 14.0;
    }
    // The login, model and effort of the last turn, like the Claude Code status line.
    let model = format!("{} {}", format::model_name(&task.model), format::effort_name(&task.effort));
    let model = model.trim();
    let run = if model.is_empty() { login.to_string() } else { format!("{login}  \u{00b7}  {model}") };
    parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &run, W::MonoMedium, 11.0, t.subtle);
    p.line_segment([pos2(r.min.x, r.max.y), pos2(r.max.x, r.max.y)], (1.0, t.hl_low));
    (r.min, title)
}

/// The line under the reply box: sub-agents on the left, the login's limits and context on the right.
fn status(ui: &mut Ui, t: &Theme, task: &Task, usage: Option<Usage>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    let p = ui.painter();
    let y = r.center().y;
    let x = context(p, t, task, pos2(r.max.x - 2.0, y));
    let gap = if x < r.max.x - 2.0 { 24.0 } else { 0.0 };
    let mode_end = if task.browser {
        parts::text(p, pos2(r.min.x + 6.0, y), Align2::LEFT_CENTER, "Browser chat", W::MonoMedium, 11.0, t.subtle).max.x
            + 16.0
    } else {
        r.min.x + 6.0
    };
    let left = if task.agents.is_empty() { mode_end } else { mode_end + 260.0 };
    if let Some(u) = usage {
        limits(p, t, u, pos2(x - gap, y), left);
    }
    if task.agents.is_empty() {
        return;
    }
    let n = task.agents.len();
    let busy = task.running_agents();
    let (label, c) = match busy {
        0 if n == 1 => ("1 sub-agent  Ctrl G".to_string(), t.subtle),
        0 => (format!("{n} sub-agents  Ctrl G"), t.subtle),
        _ if n == 1 => ("1 sub-agent working  Ctrl G".to_string(), t.readable(t.iris, t.base)),
        b => (format!("{b} of {n} sub-agents working  Ctrl G"), t.readable(t.iris, t.base)),
    };
    parts::text(p, pos2(mode_end, y), Align2::LEFT_CENTER, &label, W::MonoMedium, 11.0, c);
}

/// The task login's limits, ending at `right_center`: `5h ▬▬▬ 16% 1h 30m  7d ▬▬▬ 45% Thu 10:00`.
/// Drops reset times, then bars, when it would reach past `left`.
fn limits(p: &eframe::egui::Painter, t: &Theme, u: Usage, right_center: egui::Pos2, left: f32) {
    let now = format::now();
    let (five, seven) = u.now(now);
    let windows = [("5h", five, format::until(u.five_reset, now)), ("7d", seven, format::day_time(u.seven_reset, now))];
    let y = right_center.y;
    for detail in [2, 1, 0] {
        let mut pieces: Vec<(String, W, egui::Color32, Option<f32>)> = Vec::new();
        let mut split = 0;
        for (label, v, reset) in &windows {
            split = pieces.len();
            let c = super::limit_color(t, *v);
            pieces.push((label.to_string(), W::MonoMedium, t.muted, None));
            if detail >= 1 {
                pieces.push((String::new(), W::MonoMedium, c, Some(*v)));
            }
            let pct = format!("{}%", (v * 100.0).round() as i32);
            pieces.push((pct, W::MonoMedium, t.readable(c, t.base), None));
            if detail >= 2 && !reset.is_empty() {
                pieces.push((reset.clone(), W::MonoMedium, t.muted, None));
            }
        }
        let width = |(s, w, _, bar): &(String, W, egui::Color32, Option<f32>)| match bar {
            Some(_) => 36.0,
            None => parts::text_size(p, s, *w, 11.0).x,
        };
        // 6 px between the parts of one window, 16 px between the two windows.
        let total: f32 = pieces.iter().map(width).sum::<f32>() + 6.0 * (pieces.len() - 2) as f32 + 16.0;
        if right_center.x - total < left && detail > 0 {
            continue;
        }
        let mut x = right_center.x - total;
        for (i, pc) in pieces.iter().enumerate() {
            if i > 0 {
                x += if i == split { 16.0 } else { 6.0 };
            }
            let w = width(pc);
            match pc.3 {
                Some(v) => {
                    let bar = Rect::from_min_size(pos2(x, y - 2.5), vec2(36.0, 5.0));
                    p.rect_filled(bar, 3, t.hl_med);
                    p.rect_filled(Rect::from_min_size(bar.min, vec2(36.0 * v.clamp(0.0, 1.0), 5.0)), 3, pc.2);
                }
                None => {
                    parts::text(p, pos2(x, y), Align2::LEFT_CENTER, &pc.0, pc.1, 11.0, pc.2);
                }
            }
            x += w;
        }
        return;
    }
}

/// How full Claude's context is, at the right end of the status line: `context 312k / 400k ▬▬▬ 78%`.
/// Returns where it starts.
fn context(p: &eframe::egui::Painter, t: &Theme, task: &Task, right_center: egui::Pos2) -> f32 {
    if task.context == 0 {
        return right_center.x;
    }
    let y = right_center.y;
    let mut x = right_center.x;
    if let Some(share) = task.context_share() {
        let c = super::context_color(t, share);
        let pct = format!("{}%", (share * 100.0).round() as u32);
        let pr = parts::text(p, pos2(x, y), Align2::RIGHT_CENTER, &pct, W::MonoMedium, 11.0, t.readable(c, t.base));
        let bar = Rect::from_min_size(pos2(pr.min.x - 8.0 - 36.0, y - 2.5), vec2(36.0, 5.0));
        p.rect_filled(bar, 3, t.hl_med);
        p.rect_filled(Rect::from_min_size(bar.min, vec2(36.0 * share.clamp(0.0, 1.0), 5.0)), 3, c);
        x = bar.min.x - 8.0;
    }
    let used = match task.window {
        0 => format!("{} context", format::tokens(task.context)),
        w => format!("context {} / {}", format::tokens(task.context), format::tokens(w)),
    };
    parts::text(p, pos2(x, y), Align2::RIGHT_CENTER, &used, W::MonoMedium, 11.0, t.subtle).min.x
}

fn tag_w(p: &eframe::egui::Painter, s: &str) -> f32 {
    parts::text_size(p, s, W::SemiBold, 11.0).x + 16.0
}

/// The transcript's text size: Geist Mono at 16 px, like Claude Code in the user's terminal.
const BODY: f32 = 16.0;
/// Tool lines and errors.
const SMALL: f32 = 13.5;

fn transcript(ui: &mut Ui, t: &Theme, task: &Task, app: &mut App) {
    // Follows the end while you are there. egui's own stick_to_bottom would undo PgUp.
    let mut area = ScrollArea::vertical().id_salt(("log", task.id)).auto_shrink([false, false]);
    if let Some(to) = app.log_scroll.take() {
        area = area.vertical_scroll_offset(to);
    }
    let follow = app.log_follow && app.find.as_ref().is_none_or(|f| f.count == 0);
    let last_height = app.log_view.2;
    let dialog = app.settings_form.is_some()
        || app.rename.is_some()
        || app.new.is_some()
        || app.mcp_form.is_some()
        || app.resets_form.is_some()
        || app.bug.is_open()
        || app.agents_form.is_some()
        || app.looks_form.is_some();
    if !dialog {
        find::bar(ui, t, app, ui.max_rect());
    }
    find::start(ui, t, app);
    let out = area.show(ui, |ui| {
        ui.add_space(6.0);
        if !task.started() {
            note(ui, t, "Not started. s sends this to Claude:");
            you(ui, t, app, &task.prompt);
            return Vec::new();
        }
        let unread: Vec<String> = app.unread(task.id).into_iter().map(|s| s.trim_end().to_string()).collect();
        // Unread messages are among the last ones you sent.
        let recent: Vec<usize> =
            task.log.iter().enumerate().filter(|(_, e)| e.kind == Kind::You).map(|(i, _)| i).collect();
        let recent = &recent[recent.len().saturating_sub(unread.len())..];
        let mut mine = Vec::new();
        let mut prev: Option<Kind> = None;
        for (i, e) in task.log.iter().enumerate() {
            let small = |k: Kind| matches!(k, Kind::Tool | Kind::Script | Kind::Error | Kind::Note);
            let tight = prev.is_some_and(small) && small(e.kind);
            ui.add_space(if tight { 2.0 } else { 12.0 });
            match e.kind {
                Kind::You => {
                    let r = you(ui, t, app, &e.text);
                    sent(ui, t, r, e.at);
                    mine.push((r, e.text.clone()));
                    if recent.contains(&i) && unread.contains(&e.text) {
                        ui.add_space(4.0);
                        note(ui, t, "Not read yet. Alt+Enter sends it now, Up takes it back to edit.");
                    }
                }
                Kind::Claude => {
                    let text = crate::model::without_marker(&e.text);
                    if text.is_empty() {
                        continue;
                    }
                    let r = ui.scope(|ui| super::markdown::show(ui, t, &text, BODY, t.text)).response.rect;
                    sent(ui, t, r, e.at);
                    let shots = crate::model::previews(&e.text);
                    if !shots.is_empty() {
                        ui.add_space(10.0);
                        previews(ui, t, &shots, app, task.id);
                    }
                }
                Kind::Tool => tool(ui, t, &e.text),
                Kind::Script => script(ui, t, &e.text),
                Kind::Error => {
                    plain(ui, &e.text, font(W::Mono, SMALL), t.readable(t.love, t.base));
                }
                Kind::Note => note(ui, t, &e.text),
                Kind::Outcome => {
                    let (column, need, status) = crate::model::outcome_entry(&e.text);
                    outcome(ui, t, column, need, status);
                }
            }
            prev = Some(e.kind);
        }
        // Chats from before outcome entries: show where the card is now at the end.
        let pinned = task.log.iter().any(|e| e.kind == Kind::Outcome);
        if !pinned && task.column != Column::Working && !task.status.is_empty() && task.ask.is_none() {
            ui.add_space(14.0);
            outcome(ui, t, task.column, task.need, &task.status);
        }
        if app.working(task.id) && task.ask.is_none() {
            ui.add_space(14.0);
            working(ui, t, task);
        }
        ui.add_space(8.0);
        // New text while you are at the end: show it. Without new text, your own scrolling stays.
        // No animation: mid-way the view is not at the end yet, which would turn following off.
        if follow && (ui.min_rect().height() - last_height).abs() > 0.5 {
            ui.scroll_to_cursor_animation(Some(egui::Align::BOTTOM), egui::style::ScrollAnimation::none());
        }
        mine
    });
    let offset = out.state.clamped_offset().y;
    // The pin shows the message whose replies you read now: the last one above the view.
    let above = out.inner.iter().rev().find(|(at, _)| at.min.y + 12.0 < out.inner_rect.min.y);
    if let Some((at, text)) = above
        && !dialog
    {
        pinned(ui, t, app, text, out.inner_rect, offset, *at);
    }
    app.log_view = (offset, out.inner_rect.height(), out.content_size.y);
    app.log_follow = offset >= out.content_size.y - out.inner_rect.height() - 4.0;
    find::settle(ui, t, app, out.inner_rect);
}

/// The live row while Claude works, like Claude Code's: what it does now and for how long.
fn working(ui: &mut Ui, t: &Theme, task: &Task) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    let time = ui.input(|i| i.time) as f32;
    // The ring grows to 10.5 px around the dot; this keeps it inside the transcript.
    let dot = pos2(r.min.x + 12.0, r.center().y);
    p.circle_filled(dot, 3.5, t.iris);
    super::board::working(&p, time, dot, Rect::NOTHING, t.iris);
    // Three dots that fill up in turn, so the row moves even while a tool runs long.
    let dots = ".".repeat(1 + (time * 2.5) as usize % 3);
    let label = format!("Working{dots}");
    parts::text(&p, pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, &label, W::SemiBold, 13.0, t.text);
    let secs = (format::now() - task.entered).max(0);
    let took = if secs < 60 { format!("{secs}s") } else { format!("{}m {}s", secs / 60, secs % 60) };
    let what = if task.status.is_empty() { took } else { format!("{took}  \u{00b7}  {}", task.status) };
    let x = r.min.x + 28.0 + parts::text_size(&p, "Working...", W::SemiBold, 13.0).x + 10.0;
    let wr = Rect::from_min_max(pos2(x, r.min.y), pos2(r.max.x - 110.0, r.max.y));
    parts::text(&p.with_clip_rect(wr), pos2(x, r.center().y), Align2::LEFT_CENTER, &what, W::Medium, 12.0, t.muted);
    parts::hints(&p, t, pos2(r.max.x - 100.0, r.center().y), &[("Ctrl X", "Stop")]);
}

/// What Claude gave to look at: PNG files as pictures, the rest as links. A click opens it.
fn previews(ui: &mut Ui, t: &Theme, shots: &[String], app: &mut App, id: u64) {
    egui::Frame::NONE.fill(t.surface).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preview").font(font(W::SemiBold, 13.0)).color(t.text));
            ui.label(RichText::new("Ctrl P").font(font(W::Medium, 12.0)).color(t.muted));
        });
        for shot in shots {
            let (name, p) = crate::model::split_preview(shot);
            if let Some(tex) = app.preview_image(ui.ctx(), p) {
                let size = tex.size_vec2();
                let scale = (ui.available_width() / size.x).min(320.0 / size.y).min(1.0);
                let img = egui::Image::new(&tex).fit_to_exact_size(size * scale).corner_radius(6);
                let resp = ui.add(img.sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    app.open_shot(id, shot, shots);
                }
            }
            let shown = if crate::model::is_command(p) {
                format!("$ {p}")
            } else if p.starts_with('/') {
                format::tilde(std::path::Path::new(p))
            } else {
                p.to_string()
            };
            let iris = t.readable(t.iris, t.surface);
            let mut link = egui::text::LayoutJob::default();
            if let Some(name) = name {
                let format = egui::TextFormat::simple(font(W::SemiBold, 13.5), iris);
                link.append(&format!("{name}  \u{2197}"), 0.0, format);
                link.append(&shown, 14.0, egui::TextFormat::simple(font(W::Mono, 12.0), t.muted));
            } else {
                let format = egui::TextFormat::simple(font(W::Mono, SMALL), iris);
                link.append(&format!("{shown}  \u{2197}"), 0.0, format);
            }
            let (pos, galley, resp) = egui::Label::new(link).sense(Sense::click()).truncate().layout_in_ui(ui);
            find::mark(ui, pos, &galley);
            ui.painter().galley(pos, galley, iris);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.open_shot(id, shot, shots);
            }
        }
    });
}

/// A tool call in a code box: the tool's name, then its command or path.
fn tool(ui: &mut Ui, t: &Theme, text: &str) {
    let (name, rest) = text.split_once("  ").unwrap_or((text, ""));
    egui::Frame::NONE.fill(t.surface).corner_radius(8).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut job = egui::text::LayoutJob::default();
        let mono = |w, c| egui::TextFormat::simple(font(w, SMALL), c);
        job.append(name, 0.0, mono(W::MonoMedium, t.readable(t.iris, t.surface)));
        job.append(rest, SMALL * 0.6 * 2.0, mono(W::Mono, t.text));
        super::markdown::paint(ui, job, &[], t.text, true);
    });
}

/// The tool calls of one script in one row: `12 tools  Edit 5 · Bash 5 · Read 2`.
fn script(ui: &mut Ui, t: &Theme, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let mut counts = crate::model::by_tool(lines.iter().map(|l| l.split_once("  ").map_or(*l, |(n, _)| n)));
    counts.sort_by_key(|c| std::cmp::Reverse(c.1));
    let n = lines.len();
    let by_tool = counts.iter().map(|(name, c)| format!("{name} {c}")).collect::<Vec<_>>().join(" · ");
    egui::Frame::NONE.fill(t.surface).corner_radius(8).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut job = egui::text::LayoutJob::default();
        let mono = |w, c| egui::TextFormat::simple(font(w, SMALL), c);
        let count = format!("{n} tool{}", if n == 1 { "" } else { "s" });
        job.append(&count, 0.0, mono(W::MonoMedium, t.text));
        job.append(&by_tool, SMALL * 1.2, mono(W::Mono, t.muted));
        super::markdown::paint(ui, job, &[], t.text, true);
    });
}

fn you(ui: &mut Ui, t: &Theme, app: &mut App, text: &str) -> Rect {
    let (text, images) = crate::model::split_images(text);
    let resp = egui::Frame::NONE
        .fill(Theme::tint(t.iris, 0.08))
        .corner_radius(8)
        .inner_margin(Margin { left: 16, right: 12, top: 9, bottom: 9 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !text.is_empty() {
                super::markdown::linked(ui, t, &text, BODY, t.text, false);
            }
            ui.horizontal_wrapped(|ui| {
                for p in &images {
                    let Some(tex) = app.preview_image(ui.ctx(), &p.to_string_lossy()) else {
                        ui.label(RichText::new("Image is gone").font(font(W::Medium, 12.0)).color(t.muted));
                        continue;
                    };
                    let size = tex.size_vec2();
                    let scale = (240.0 / size.x).min(160.0 / size.y).min(1.0);
                    let img = egui::Image::new(&tex).fit_to_exact_size(size * scale).corner_radius(6);
                    let resp = ui.add(img.sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        super::markdown::open(&p.to_string_lossy());
                    }
                }
            });
        });
    resp.response.rect
}

/// Your message for the part of the chat in view, pinned to the top once it scrolls out of view,
/// like in Claude Code. A click scrolls back to it.
fn pinned(ui: &mut Ui, t: &Theme, app: &mut App, text: &str, view: Rect, offset: f32, at: Rect) {
    let (text, _) = crate::model::split_images(text);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let w = view.width() - 44.0;
    let mut job = egui::text::LayoutJob::simple(text, font(W::MonoMedium, 13.0), t.text, w);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('\u{2026}');
    let galley = ui.painter().layout_job(job);
    let r = Rect::from_min_size(view.min, vec2(view.width(), galley.size().y + 18.0));
    let resp =
        ui.interact(r, ui.scope_id().with("pinned"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    // Its own layer: drawn on the chat's own painter, the scrolled text covered it.
    let layer = egui::LayerId::new(egui::Order::Middle, ui.scope_id().with("pinned layer"));
    let p = ui.ctx().layer_painter(layer).with_clip_rect(view);
    p.rect_filled(Rect::from_min_max(view.min, pos2(view.max.x, r.max.y + 8.0)), CornerRadius::same(0), t.base);
    let fill = Theme::tint(t.iris, if resp.hovered() { 0.16 } else { 0.10 });
    p.rect_filled(r, CornerRadius::same(8), fill);
    p.galley(r.min + vec2(16.0, 9.0), galley, t.text);
    if resp.clicked() {
        app.log_scroll = Some((offset + at.min.y - view.min.y - 8.0).max(0.0));
        app.log_follow = false;
    }
}

/// When a message was sent, like `Dec 27, 14:56`, in the gap above it while the pointer is on it.
fn sent(ui: &Ui, t: &Theme, message: Rect, at: i64) {
    let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), message.y_range());
    if at > 0 && ui.rect_contains_pointer(row) {
        let when = format::date_time(at, format::now());
        // Left of the scroll bar.
        let right = row.right_top() - vec2(12.0, 2.0);
        parts::text(ui.painter(), right, Align2::RIGHT_BOTTOM, &when, W::Medium, 12.0, t.muted);
    }
}

fn note(ui: &mut Ui, t: &Theme, text: &str) {
    plain(ui, text, font(W::Medium, 12.0), t.muted);
}

fn plain(ui: &mut Ui, text: &str, font: egui::FontId, color: egui::Color32) {
    let job = egui::text::LayoutJob::simple(text.to_string(), font, color, ui.available_width());
    super::markdown::paint(ui, job, &[], color, true);
}

/// Where a turn left the card. It stays at that point of the chat; new messages come below it.
fn outcome(ui: &mut Ui, t: &Theme, column: Column, need: crate::model::Need, status: &str) {
    let c = super::color_of(t, column, need);
    let label = if column == Column::Done { "Done" } else { need.label() };
    egui::Frame::NONE.fill(Theme::tint(c, 0.10)).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(label).font(font(W::SemiBold, 13.0)).color(t.readable(c, t.base)));
                super::markdown::linked(ui, t, status, 13.0, t.text, true);
            });
        },
    );
}

fn ask_panel(ui: &mut Ui, t: &Theme, task: &Task) {
    let Some(ask) = &task.ask else { return };
    egui::Frame::NONE.fill(Theme::tint(t.gold, 0.10)).corner_radius(10).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        let head = format!("Claude wants to use {}", ask.tool);
        ui.label(RichText::new(head).font(font(W::SemiBold, 14.0)).color(t.text));
        egui::Frame::NONE.fill(t.base).corner_radius(6).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let s = if ask.summary.is_empty() { ask.input.to_string() } else { ask.summary.clone() };
            ui.label(RichText::new(format::line(&s, 400)).font(font(W::Mono, 12.5)).color(t.text));
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        let p = ui.painter();
        let x = parts::hints(p, t, r.left_center(), &[("y", "Allow"), ("a", "Always allow"), ("d", "Deny")]);
        parts::text(
            p,
            pos2(x, r.center().y),
            Align2::LEFT_CENTER,
            "or type what to do instead",
            W::Medium,
            12.0,
            t.muted,
        );
    });
}

/// Returns the box's rect.
fn reply_box(ui: &mut Ui, t: &Theme, app: &mut App, task: &Task) -> Rect {
    let id = reply_id(task.id);
    if std::mem::take(&mut app.focus_reply) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let hint = match (task.column, task.ask.is_some()) {
        (_, true) => "Tell Claude what to do instead. Enter denies with this.",
        _ if !task.started() => "Or write a different first message. Enter starts.",
        (Column::Working, _) if !app.unread(task.id).is_empty() => {
            "Add something while Claude works. Alt+Enter sends now, Up edits what Claude has not read."
        }
        (Column::Working, _) => "Add something while Claude works. Enter sends, Alt+Enter stops Claude and sends now.",
        _ => "Reply to Claude. Enter sends, Shift+Enter adds a line, / picks a skill.",
    };
    let (r, area) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::click());
    // The text field is one row high, so a click below it lands here. Put the cursor at the end.
    // Focus comes next frame: egui takes it from the field on this frame's click outside it.
    if area.clicked() {
        app.focus_reply = true;
        ui.ctx().request_repaint();
        let end = app.drafts.get(&task.id).map_or(0, |d| d.chars().count());
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
        state.store(ui.ctx(), id);
    }
    let focused = ui.memory(|m| m.has_focus(id));
    if area.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    let fill = if focused { t.surface.lerp_to_gamma(t.iris, 0.08) } else { t.surface };
    ui.painter().rect_filled(r, CornerRadius::same(10), fill);
    let draft = app.drafts.entry(task.id).or_default();
    let edit = TextEdit::multiline(draft)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 17.0)).color(t.muted))
        .font(font(W::Medium, 17.0))
        .text_color(t.text)
        .desired_width(r.width() - 28.0)
        // One row to start, so the first line never scrolls out of the box.
        .desired_rows(1)
        .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
    let inner = Rect::from_min_max(r.min + vec2(14.0, 10.0), r.max - vec2(14.0, 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt(("reply", task.id)).auto_shrink([false, false]).stick_to_bottom(true).show(
            ui,
            |ui| {
                ui.add(edit);
            },
        );
    });
    if !focused {
        let p = ui.painter();
        let k = parts::kbd_size(p, "r");
        parts::kbd(p, t, pos2(r.max.x - 12.0 - k.x, r.max.y - 16.0), "r");
    }
    r
}
