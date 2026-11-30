use std::path::PathBuf;

use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Frame, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::list::{state, tile};
use crate::actions::Action;
use crate::app::App;
use crate::format;
use crate::model::{Health, Kind, Port, Server};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const LABEL_W: f32 = 116.0;
const ROW_H: f32 = 30.0;

/// What a click in the pane asks for. The pane collects these and runs them after drawing.
enum Act {
    Copy(String),
    Open(String),
    Folder(PathBuf),
    Terminal(PathBuf),
    Stop,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let Some(s) = app.selected_server().cloned() else {
        let msg = if app.snap.as_ref().is_some_and(|s| !s.servers.is_empty()) { "Select a server" } else { "" };
        parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, msg, W::Medium, 13.0, t.muted);
        return;
    };
    let mut acts = Vec::new();
    let inner = rect.shrink2(vec2(22.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        header(ui, t, app, &s, &mut acts);
        ui.add_space(14.0);
        ScrollArea::vertical().id_salt(("detail", &s.key)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            page(ui, t, &s, &mut acts);
            ui.add_space(20.0);
            if s.ports.len() > 1 {
                ports(ui, t, &s, &mut acts);
                ui.add_space(20.0);
            }
            project(ui, t, &s, &mut acts);
            process(ui, t, &s, &mut acts);
            ui.add_space(12.0);
        });
    });

    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Copy(s) => app.copied(&ctx, &s),
            Act::Open(u) => app.act(&ctx, Action::Open(u)),
            Act::Folder(d) => app.act(&ctx, Action::Folder(d)),
            Act::Terminal(d) => app.act(&ctx, Action::Terminal(d)),
            Act::Stop => app.stop_selected(&ctx),
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, app: &mut App, s: &Server, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    let rect = Rect::from_min_size(pos2(row.min.x, row.center().y - 24.0), vec2(48.0, 48.0));
    let icon = app.icon(ui.ctx(), s);
    tile(ui, t, rect, s, icon);

    // The buttons draw first, so the name gets the room that is left.
    let x = rect.max.x + 14.0;
    let narrow = row.width() < 560.0;
    let area = Rect::from_min_max(pos2(x, row.min.y), row.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    if s.can_stop() {
        stop_button(&mut child, t, app, s, narrow, acts);
    }
    if let Some(port) = s.main_port() {
        let url = address(s, port);
        if parts::icon_button(&mut child, t, Icon::Copy, false).on_hover_text("Copy the address (Ctrl C)").clicked() {
            acts.push(Act::Copy(url.clone()));
        }
        if s.kind != Kind::Other {
            let hint = (!narrow).then_some("Enter");
            let open = parts::button(&mut child, t, "Open", Btn::Primary, Some(Icon::Open), hint);
            if open.on_hover_text(format!("Open {url} in the browser")).clicked() {
                acts.push(Act::Open(url));
            }
        }
    }
    let buttons_left = child.min_rect().min.x;

    let text_w = (buttons_left - 16.0 - x).max(40.0);
    let line = |s: &str, w: W, size: f32, c| {
        let mut job = LayoutJob::single_section(
            s.to_string(),
            TextFormat { font_id: font(w, size), color: c, ..Default::default() },
        );
        job.wrap = TextWrapping::truncate_at_width(text_w);
        p.layout_job(job)
    };
    let name = if s.name() == s.repo { s.repo.clone() } else { format!("{} / {}", s.repo, s.name()) };
    let g = line(&name, W::Bold, 18.0, t.text);
    p.galley(pos2(x, row.center().y - 11.0 - g.size().y / 2.0), g, t.text);
    let sub = match s.kind {
        Kind::Dev => s.framework.clone(),
        Kind::Container => format!("Container of {}", s.framework),
        Kind::Other => format!("Runs as {}", if s.user.is_empty() { "another user" } else { &s.user }),
    };
    let sub = match s.started {
        0 => sub,
        at => format!("{sub} \u{00b7} up for {}", format::age(at, format::now())),
    };
    let g = line(&sub, W::Medium, 12.0, t.subtle);
    p.galley(pos2(x, row.center().y + 13.0 - g.size().y / 2.0), g, t.subtle);
}

fn stop_button(ui: &mut Ui, t: &Theme, app: &App, s: &Server, narrow: bool, acts: &mut Vec<Act>) {
    let armed = app.is_armed(&s.key);
    let force = app.survivor.as_ref() == Some(&s.key);
    let (label, kind) = match (force, armed) {
        (false, false) => ("Stop", Btn::Secondary),
        (false, true) => ("Click again to stop", Btn::Danger),
        (true, false) => ("Force stop", Btn::Secondary),
        (true, true) => ("Click again to kill", Btn::Danger),
    };
    let hint = (!narrow && !armed).then_some("Del");
    let n = s.procs.len();
    let tip = match (&s.container, force) {
        (Some(_), _) => "Stop the container".to_string(),
        (None, true) => "It ignored SIGTERM. This sends SIGKILL, so it cannot clean up.".to_string(),
        (None, false) if n > 1 => format!("Sends SIGTERM to its {n} processes (Del, twice)"),
        _ => "Sends SIGTERM (Del, twice)".to_string(),
    };
    let resp = ui.add_enabled_ui(app.busy == 0, |ui| parts::button(ui, t, label, kind, Some(Icon::Stop), hint)).inner;
    if resp.on_hover_text(tip).clicked() {
        acts.push(Act::Stop);
    }
}

/// The URL in large type, what the page says it is, and how it answers.
fn page(ui: &mut Ui, t: &Theme, s: &Server, acts: &mut Vec<Act>) {
    let Some(port) = s.main_port() else { return };
    let (c, word) = state(t, s);
    let border = match s.probe().map(|p| p.health) {
        Some(Health::Silent) => t.love,
        _ => t.hl_med,
    };
    let frame = Frame::NONE
        .fill(t.base.lerp_to_gamma(t.surface, 0.4))
        .corner_radius(10)
        .inner_margin(18)
        .stroke(Stroke::new(1.0, border));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        let p = ui.painter().clone();
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy it");
        let uc = if resp.hovered() { t.iris } else { t.text };
        let ur = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, &address(s, port), W::MonoMedium, 17.0, uc);
        if resp.hovered() {
            parts::icon(&p, pos2(ur.max.x + 16.0, r.center().y), Icon::Copy, 13.0, t.subtle);
        }
        if resp.clicked() {
            acts.push(Act::Copy(address(s, port)));
        }
        if !word.is_empty() {
            let w = parts::text_size(&p, &word, W::SemiBold, 11.0).x + 16.0;
            parts::tag(&p, t, pos2(r.max.x - w, r.center().y), &word, c, false);
        }
        let label = |ui: &mut Ui, s: &str, w: W, size: f32, c| {
            ui.add(Label::new(RichText::new(s).font(font(w, size)).color(c)).wrap().selectable(true));
        };
        if let Some(pr) = s.probe() {
            if !pr.title.is_empty() {
                label(ui, &pr.title, W::SemiBold, 15.0, t.text);
            }
            label(ui, &answer(pr), W::Medium, 12.5, t.subtle);
        } else if s.kind != Kind::Other {
            label(ui, "Asking for the page", W::Medium, 12.5, t.subtle);
        }
        let reach =
            if port.lan { "Other devices on your network can reach it" } else { "Only this computer can reach it" };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        let ic = if port.lan { Icon::Globe } else { Icon::Server };
        parts::icon(&p, pos2(r.min.x + 7.0, r.center().y), ic, 13.0, t.muted);
        let at = pos2(r.min.x + 22.0, r.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, reach, W::Medium, 12.0, t.muted);
    });
}

fn answer(p: &crate::model::Probe) -> String {
    let time = if p.millis >= 1000 { format!("{:.1} s", p.millis as f32 / 1000.0) } else { format!("{} ms", p.millis) };
    let by = if p.server.is_empty() { String::new() } else { format!(", {}", p.server) };
    match p.health {
        Health::Up if p.incomplete => format!("Redirects to {}, which is slow to answer", p.redirect),
        Health::Up if (300..400).contains(&p.status) => format!("{} to {} in {time}{by}", p.status, p.redirect),
        Health::Up | Health::Error if !p.redirect.is_empty() => {
            format!("Redirects to {}, then {} {} in {time}{by}", p.redirect, p.status, p.reason)
        }
        Health::Up | Health::Error => {
            let reason = if p.reason.is_empty() { String::new() } else { format!(" {}", p.reason) };
            format!("{}{reason} in {time}{by}", p.status)
        }
        Health::Tls => "Answers over HTTPS".into(),
        Health::NotHttp => "Takes connections, but does not speak HTTP".into(),
        Health::Silent => "Listens, but does not answer. It may still be starting.".into(),
    }
}

/// A port that is not probed may speak anything, so it has no URL.
fn address(s: &Server, p: &Port) -> String {
    if s.kind == Kind::Other { p.label() } else { p.url() }
}

fn section_title(ui: &mut Ui, t: &Theme, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, title, W::SemiBold, 12.0, t.subtle);
    ui.painter().hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(4.0);
}

fn ports(ui: &mut Ui, t: &Theme, s: &Server, acts: &mut Vec<Act>) {
    section_title(ui, t, "Ports");
    for p in &s.ports {
        let what = port_note(p);
        info_row(ui, t, &p.port.to_string(), &what, Some(p.url()), false, acts);
    }
}

fn port_note(p: &Port) -> String {
    let Some(x) = &p.probe else { return p.label() };
    match x.health {
        Health::Up | Health::Error if !x.title.is_empty() => format!("{} {}", x.status, x.title),
        Health::Up | Health::Error => format!("{} {}", x.status, x.reason).trim().to_string(),
        Health::Tls => "HTTPS".into(),
        Health::NotHttp if p.ephemeral() => "Internal, like a debugger".into(),
        Health::NotHttp => "Not HTTP, like live reload".into(),
        Health::Silent => "No answer".into(),
    }
}

fn project(ui: &mut Ui, t: &Theme, s: &Server, acts: &mut Vec<Act>) {
    if s.kind == Kind::Other || s.cwd.as_os_str().is_empty() {
        return;
    }
    section_title(ui, t, "Project");
    info_row(ui, t, "Repository", &s.repo, None, false, acts);
    if s.in_git {
        let place = s.worktree.as_ref().map_or("Main checkout".to_string(), |w| format!("Worktree {w}"));
        info_row(ui, t, "Checkout", &place, None, false, acts);
    }
    if !s.branch.is_empty() {
        info_row(ui, t, "Branch", &s.branch, Some(s.branch.clone()), true, acts);
    }
    info_row(ui, t, "Folder", &format::tilde(&s.cwd), Some(s.cwd.display().to_string()), true, acts);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if parts::button(ui, t, "Open folder", Btn::Secondary, Some(Icon::Folder), Some("F")).clicked() {
            acts.push(Act::Folder(s.cwd.clone()));
        }
        if parts::button(ui, t, "Open terminal", Btn::Secondary, Some(Icon::Terminal), Some("T")).clicked() {
            acts.push(Act::Terminal(s.cwd.clone()));
        }
    });
    ui.add_space(20.0);
}

fn process(ui: &mut Ui, t: &Theme, s: &Server, acts: &mut Vec<Act>) {
    if s.procs.is_empty() {
        if s.kind == Kind::Other {
            section_title(ui, t, "Process");
            info_row(ui, t, "User", &s.user, None, false, acts);
            let why = "It runs as another user, so its process is not readable";
            ui.label(RichText::new(why).font(font(W::Medium, 12.0)).color(t.muted));
        }
        return;
    }
    section_title(ui, t, if s.procs.len() == 1 { "Process" } else { "Processes" });
    info_row(ui, t, "CPU", &format!("{:.1}% of one core", s.cpu), None, false, acts);
    info_row(ui, t, "Memory", &format::bytes(s.rss), None, false, acts);
    ui.add_space(6.0);
    for q in &s.procs {
        proc_row(ui, t, q, acts);
    }
}

fn proc_row(ui: &mut Ui, t: &Theme, q: &crate::model::Proc, acts: &mut Vec<Act>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let p = ui.painter().clone();
    if resp.hovered() {
        p.rect_filled(r.expand2(vec2(6.0, 0.0)), CornerRadius::same(6), t.overlay);
    }
    let mid = r.center().y;
    let x = r.min.x + q.depth.min(8) as f32 * 14.0;
    let pid = parts::text(&p, pos2(x, mid), Align2::LEFT_CENTER, &q.pid.to_string(), W::Mono, 11.5, t.muted);
    let mem = parts::text(&p, pos2(r.max.x, mid), Align2::RIGHT_CENTER, &format::bytes(q.rss), W::Mono, 11.5, t.subtle);
    let left = pid.max.x + 12.0;
    let mut job = LayoutJob::single_section(
        short_cmd(&q.cmd),
        TextFormat { font_id: font(W::Mono, 12.0), color: t.text, ..Default::default() },
    );
    job.wrap = TextWrapping::truncate_at_width((mem.min.x - left - 14.0).max(30.0));
    let g = p.layout_job(job);
    p.galley(pos2(left, mid - g.size().y / 2.0), g, t.text);
    let tip: String = q.cmd.chars().take(600).collect();
    if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{tip}\n\nClick to copy")).clicked() {
        acts.push(Act::Copy(q.cmd.clone()));
    }
}

/// The command with each path cut to its last part, and loader flags left out.
fn short_cmd(cmd: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut skip = false;
    for a in cmd.split_whitespace() {
        if std::mem::take(&mut skip) {
            continue;
        }
        if matches!(a, "--require" | "--import" | "-r" | "--loader") {
            skip = true;
            continue;
        }
        out.push(if a.starts_with('/') || a.contains("/node_modules/") || a.starts_with("node_modules/") {
            a.rsplit('/').next().unwrap_or(a)
        } else {
            a
        });
    }
    out.join(" ")
}

fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, copy: Option<String>, mono: bool, acts: &mut Vec<Act>) {
    let sense = if copy.is_some() { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), sense);
    let p = ui.painter().clone();
    let mid = r.center().y;
    let hover = copy.is_some() && resp.hovered();
    if hover {
        p.rect_filled(r.expand2(vec2(6.0, 0.0)), CornerRadius::same(6), t.overlay);
    }
    parts::text(&p, pos2(r.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    let x = r.min.x + LABEL_W;
    let room = (r.max.x - x - 24.0).max(20.0);
    let mut job = LayoutJob::single_section(
        value.to_string(),
        TextFormat { font_id: font(if mono { W::Mono } else { W::Medium }, 12.5), color: t.text, ..Default::default() },
    );
    job.wrap = TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let truncated = g.size().x >= room - 1.0;
    p.galley(pos2(x, mid - g.size().y / 2.0), g, t.text);
    if hover {
        parts::icon(&p, pos2(r.max.x - 8.0, mid), Icon::Copy, 13.0, t.subtle);
    }
    let Some(copy) = copy else {
        if truncated {
            resp.on_hover_text(value);
        }
        return;
    };
    let tip = if truncated { value.to_string() } else { format!("Copy {copy}") };
    if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip).clicked() {
        acts.push(Act::Copy(copy));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_commands() {
        let c = "/usr/bin/node --require /p/node_modules/tsx/pre.cjs --import file:///x server/entry.js";
        assert_eq!(short_cmd(c), "node server/entry.js");
        assert_eq!(
            short_cmd("node node_modules/.bin/../vite/bin/vite.js dev --port 3072"),
            "node vite.js dev --port 3072"
        );
    }
}
