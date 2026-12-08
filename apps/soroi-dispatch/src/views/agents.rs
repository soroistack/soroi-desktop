use eframe::egui::{self, Align2, Color32, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::modal;
use crate::app::App;
use crate::model::{Agent, AgentState};
use crate::theme::parts;
use crate::theme::{Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(f) = &app.agents_form else { return };
    let Some(task) = app.task(f.task) else { return };
    let row = f.row.min(task.agents.len().saturating_sub(1));
    let agents = task.agents.clone();
    let title = task.title.clone();
    let time = ctx.input(|i| i.time) as f32;
    let mut clicked = None;
    modal::show(ctx, t, "agents", 760.0, |ui| {
        let busy = agents.iter().filter(|a| a.state == AgentState::Running).count();
        let note = if busy > 0 { format!("{title}  \u{00b7}  {busy} working") } else { title };
        modal::heading(ui, t, "Sub-agents", &note);
        if agents.is_empty() {
            modal::label(ui, t, "Claude has not started a sub-agent in this chat.");
        } else {
            ScrollArea::vertical().id_salt("dispatch-agents-list").max_height(232.0).auto_shrink([false, true]).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (i, a) in agents.iter().enumerate() {
                        if agent_row(ui, t, a, i == row, time) {
                            clicked = Some(i);
                        }
                    }
                    ui.spacing_mut().item_spacing.y = 0.0;
                },
            );
            if let Some(a) = agents.get(row) {
                ui.add_space(14.0);
                details(ui, t, a);
            }
        }
        modal::error(ui, t, None);
        let mut hints = Vec::new();
        if agents.len() > 1 {
            hints.push(("\u{2191}\u{2193}", "Sub-agent"));
        }
        hints.push(("Esc", "Close"));
        modal::hints(ui, t, &hints);
    });
    if let (Some(i), Some(f)) = (clicked, &mut app.agents_form) {
        f.row = i;
    }
}

fn state(t: &Theme, a: &Agent) -> (&'static str, Color32) {
    match a.state {
        AgentState::Running => ("working", t.iris),
        AgentState::Done => ("done", t.foam),
        AgentState::Failed => ("failed", t.love),
        AgentState::Stopped => ("stopped", t.muted),
    }
}

/// How long it ran, like `24 s` or `3 min`.
fn took(a: &Agent) -> String {
    let s = a.ms / 1000;
    match s {
        0 if a.state == AgentState::Running => String::new(),
        0 => "under 1 s".into(),
        1..60 => format!("{s} s"),
        _ => format!("{} min", s / 60),
    }
}

/// One agent: what it does and its type, and on the right its state and time. True when clicked.
fn agent_row(ui: &mut Ui, t: &Theme, a: &Agent, on: bool, time: f32) -> bool {
    let (r, resp) = modal::frame(ui, t, 52.0, on);
    if on {
        resp.scroll_to_me(None);
    }
    let p = ui.painter().with_clip_rect(r.shrink(1.0));
    let (top, bottom) = (r.min.y + 17.0, r.max.y - 16.0);
    let (label, c) = state(t, a);
    let c = t.readable(c, t.surface);
    let sr = parts::text(&p, pos2(r.max.x - 14.0, top), Align2::RIGHT_CENTER, label, W::SemiBold, 12.0, c);
    if a.state == AgentState::Running {
        let dot = pos2(sr.min.x - 10.0, top);
        p.circle_filled(dot, 3.5, c);
        super::board::working(&p, time, dot, Rect::NOTHING, c);
    }
    let tr = parts::text(&p, pos2(r.max.x - 14.0, bottom), Align2::RIGHT_CENTER, &took(a), W::Medium, 12.0, t.muted);
    let clip = |right: f32| p.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 24.0, r.max.y)));
    let what = if a.description.is_empty() { "Sub-agent" } else { &a.description };
    let name_c = if a.state == AgentState::Running || on { t.text } else { t.subtle };
    parts::text(&clip(sr.min.x), pos2(r.min.x + 14.0, top), Align2::LEFT_CENTER, what, W::SemiBold, 13.0, name_c);
    let kind = if a.kind.is_empty() { "general-purpose" } else { &a.kind };
    parts::text(&clip(tr.min.x), pos2(r.min.x + 14.0, bottom), Align2::LEFT_CENTER, kind, W::Medium, 12.0, t.muted);
    resp.clicked()
}

/// The selected agent: what Claude asked it, and what it does now or why it failed.
fn details(ui: &mut Ui, t: &Theme, a: &Agent) {
    ScrollArea::vertical()
        .id_salt(("dispatch-agent", a.id.as_str()))
        .max_height(220.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if !a.prompt.is_empty() {
                modal::label(ui, t, "Claude asked");
                text(ui, t, &a.prompt, W::Medium, 13.0, t.subtle, 6);
            }
            let (head, body) = match a.state {
                AgentState::Running => ("Now", a.steps.last().map(String::as_str).unwrap_or("Starting")),
                AgentState::Failed if !a.report.is_empty() => ("Why it failed", a.report.as_str()),
                _ => return,
            };
            ui.add_space(10.0);
            modal::label(ui, t, head);
            text(ui, t, body, W::Medium, 13.0, t.subtle, 3);
        });
}

fn text(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, c: Color32, rows: usize) {
    let width = ui.available_width() - 8.0;
    let g = parts::wrapped(ui.painter(), s, w, size, c, width, rows);
    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y + 2.0), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
}
