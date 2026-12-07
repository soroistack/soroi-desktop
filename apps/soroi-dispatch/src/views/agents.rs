use eframe::egui::{self, Align2, Color32, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::modal;
use crate::app::App;
use crate::format;
use crate::model::{Agent, AgentState};
use crate::theme::parts;
use crate::theme::{Theme, W};

/// Only the newest steps show. Older ones are counted.
const STEPS_SHOWN: usize = 60;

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

/// "21 tools · 30.6k tokens · 24 s"
fn numbers(a: &Agent) -> String {
    let mut parts = Vec::new();
    if a.tools > 0 {
        parts.push(format::count(a.tools as usize, "tool"));
    }
    if a.tokens > 0 {
        let k = a.tokens as f64 / 1000.0;
        parts.push(if k < 10.0 { format!("{k:.1}k tokens") } else { format!("{k:.0}k tokens") });
    }
    if a.ms > 0 {
        let s = a.ms / 1000;
        parts.push(if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) });
    }
    parts.join("  \u{00b7}  ")
}

/// One agent: what it does and its type, and on the right its state and numbers. True when clicked.
fn agent_row(ui: &mut Ui, t: &Theme, a: &Agent, on: bool, time: f32) -> bool {
    let (r, resp) = modal::frame(ui, t, 52.0, on);
    if on {
        resp.scroll_to_me(None);
    }
    let p = ui.painter().with_clip_rect(r.shrink(1.0));
    let (top, bottom) = (r.min.y + 17.0, r.max.y - 16.0);
    let (label, c) = state(t, a);
    let c = t.readable(c, t.surface);
    let sr = parts::text(&p, pos2(r.max.x - 12.0, top), Align2::RIGHT_CENTER, label, W::SemiBold, 12.0, c);
    if a.state == AgentState::Running {
        let dot = pos2(sr.min.x - 10.0, top);
        p.circle_filled(dot, 3.5, c);
        super::board::working(&p, time, dot, Rect::NOTHING, c);
    }
    let nr = parts::text(&p, pos2(r.max.x - 12.0, bottom), Align2::RIGHT_CENTER, &numbers(a), W::Medium, 12.0, t.muted);
    let clip = |right: f32| p.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 24.0, r.max.y)));
    let what = if a.description.is_empty() { "Sub-agent" } else { &a.description };
    let name_c = if a.state == AgentState::Running || on { t.text } else { t.subtle };
    parts::text(&clip(sr.min.x), pos2(r.min.x + 14.0, top), Align2::LEFT_CENTER, what, W::SemiBold, 13.0, name_c);
    let mut kind = if a.kind.is_empty() { "general-purpose".to_string() } else { a.kind.clone() };
    if a.background {
        kind.push_str("  \u{00b7}  background");
    }
    if let Some(last) = a.steps.last().filter(|_| a.state == AgentState::Running) {
        kind = format!("{kind}  \u{00b7}  {last}");
    }
    parts::text(
        &clip(nr.min.x),
        pos2(r.min.x + 14.0, bottom),
        Align2::LEFT_CENTER,
        &kind,
        W::MonoMedium,
        11.5,
        t.muted,
    );
    resp.clicked()
}

/// The selected agent: what Claude asked it, its tool calls and its report.
fn details(ui: &mut Ui, t: &Theme, a: &Agent) {
    ScrollArea::vertical()
        .id_salt(("dispatch-agent", a.id.as_str()))
        .max_height(340.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if !a.prompt.is_empty() {
                modal::label(ui, t, "Claude asked");
                text(ui, t, &a.prompt, W::Medium, 12.5, t.subtle, 8);
                ui.add_space(10.0);
            }
            modal::label(ui, t, "Steps");
            if a.steps.is_empty() {
                text(ui, t, "No tool calls yet.", W::Medium, 12.5, t.muted, 1);
            }
            let skip = a.steps.len().saturating_sub(STEPS_SHOWN);
            if skip > 0 {
                text(ui, t, &format!("{} earlier", format::count(skip, "step")), W::Medium, 12.0, t.muted, 1);
            }
            for s in &a.steps[skip..] {
                text(ui, t, s, W::Mono, 12.0, t.subtle, 1);
            }
            ui.add_space(10.0);
            modal::label(ui, t, "Report");
            if a.report.is_empty() {
                let why = match a.state {
                    AgentState::Running => "Not back yet.",
                    _ => "It gave no report.",
                };
                text(ui, t, why, W::Medium, 12.5, t.muted, 1);
            } else {
                ui.scope(|ui| super::markdown::show(ui, t, &a.report, 13.5, t.text));
            }
        });
}

fn text(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, c: Color32, rows: usize) {
    let width = ui.available_width() - 8.0;
    let g = parts::wrapped(ui.painter(), s, w, size, c, width, rows);
    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y + 2.0), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
}
