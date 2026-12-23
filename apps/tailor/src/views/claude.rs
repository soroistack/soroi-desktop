use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{Align, Align2, Color32, Label, Layout, RichText, Sense, Ui, UiBuilder, pos2, vec2};

use super::{grid, notice, page_head, para, row, section, wrapped};
use crate::app::App;
use crate::sys::claude::{Claude, Request, Tool};
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W, font};

/// Requests that show before "Show all".
const FEW: usize = 5;

pub fn summary(app: &App) -> &'static str {
    match app.claude.as_ref() {
        None => "",
        Some(Err(_)) => "Needs soroi-mcp",
        Some(Ok(c)) => match c.state.as_str() {
            "off" => "Off",
            "confirm" => "Waits for you in the browser",
            "connected" => "On",
            "offline" => "On, no connection",
            _ => "Connecting",
        },
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Claude", "Use this computer from the Claude app on your phone or the web, through your Soroi account.");
    app.watch_claude(ui.ctx());
    let c = match app.claude.clone() {
        None => return para(ui, t, "Reading what is allowed"),
        Some(Err(_)) => {
            notice(ui, t, t.gold, "This page needs the package soroi-mcp, 0.3.0 or newer. Install it and open this page again.", None);
            return;
        }
        Some(Ok(c)) => c,
    };
    access(ui, t, app, &c);
    requests(ui, t, app, &c.log);

    section(ui, t, "Folders", Some("Hidden files never go out"));
    para(ui, t, "Tools that read or change files work only in these folders.");
    folders(ui, t, app, &c);

    let (changing, reading): (Vec<&Tool>, Vec<&Tool>) = c.tools.iter().partition(|x| x.changes);
    section(ui, t, "May read", Some(&count(&c, &reading)));
    tools(ui, t, app, &c, &reading);
    section(ui, t, "May change", Some(&count(&c, &changing)));
    para(ui, t, "These change something or open a window here. In the Claude app you can also make Claude ask you before each one.");
    tools(ui, t, app, &c, &changing);
}

fn count(c: &Claude, tools: &[&Tool]) -> String {
    let on = tools.iter().filter(|x| c.allowed.contains(&x.name)).count();
    format!("{on} of {} allowed", tools.len())
}

fn access(ui: &mut Ui, t: &Theme, app: &mut App, c: &Claude) {
    section(ui, t, "Access", None);
    let on = c.state != "off";
    row(ui, t, "Allow access", "Turning it off cuts the connection at once, also in the middle of a request.", |ui| {
        if parts::switch(ui, t, on).clicked() {
            app.claude_do(&[if on { "off" } else { "on" }]);
        }
        ui.add_space(6.0);
        let (text, color) = match c.state.as_str() {
            "off" if c.note.is_empty() => ("Off. No app on another device can reach this computer.".to_string(), t.muted),
            "off" => (c.note.clone(), t.gold),
            "confirm" => (format!("Confirm it in the browser. The code there must be {}.", c.code), t.text),
            "connected" => ("On. Only the agents you pick in Soroi can use it.".into(), t.text),
            "offline" => ("On, but Soroi does not answer. It tries again by itself.".into(), t.gold),
            _ => ("Connecting".into(), t.muted),
        };
        let width = ui.available_width();
        ui.allocate_ui(vec2(width, 20.0), |ui| ui.add(Label::new(RichText::new(text).font(font(W::Medium, 12.5)).color(t.readable(color, t.surface)))));
        ui.end_row();
        if c.state == "confirm" && parts::button(ui, t, "Open the page again", Btn::Secondary, None).clicked() {
            app.claude_do(&["on"]);
        }
        if c.state == "connected" && parts::button(ui, t, "Pick agents", Btn::Secondary, None).clicked() {
            app.open_agents();
        }
    });
}

fn requests(ui: &mut Ui, t: &Theme, app: &mut App, log: &[Request]) {
    section(ui, t, "What agents asked for", None);
    if log.is_empty() {
        return para(ui, t, "Nothing yet. Every request that reaches this computer shows here, also a refused one.");
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let shown = if app.claude_all { log.len() } else { FEW };
    for r in log.iter().take(shown) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter().clone();
        let refused = !r.refused.is_empty();
        let title = if refused { format!("{}, refused", r.title) } else { r.title.clone() };
        let color = if refused { t.readable(t.love, t.surface) } else { t.text };
        parts::text(&p, rect.min + vec2(0.0, 3.0), Align2::LEFT_TOP, &title, W::SemiBold, 12.5, color);
        let when = format!("{}, {}", r.agent, ago(now.saturating_sub(r.at)));
        parts::text(&p, pos2(rect.max.x, rect.min.y + 3.0), Align2::RIGHT_TOP, &when, W::Medium, 11.5, t.muted);
        let args = if r.args == "{}" { "No input" } else { r.args.as_str() };
        one_line(ui, t, pos2(rect.min.x, rect.min.y + 21.0), if refused { &r.refused } else { args }, rect.width(), t.muted);
        resp.on_hover_text(if refused { format!("{}\n\n{}", r.refused, r.args) } else { r.args.clone() });
    }
    if log.len() > FEW {
        ui.add_space(4.0);
        let label = if app.claude_all { "Show fewer" } else { "Show all" };
        if parts::button(ui, t, label, Btn::Secondary, None).clicked() {
            app.claude_all = !app.claude_all;
        }
    }
    ui.add_space(8.0);
}

fn one_line(ui: &Ui, t: &Theme, at: eframe::egui::Pos2, s: &str, width: f32, c: Color32) {
    let format = eframe::egui::TextFormat { font_id: font(W::Mono, 11.0), color: c, ..Default::default() };
    let mut job = eframe::egui::text::LayoutJob::single_section(s.to_string(), format);
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(width);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(at, g, t.muted);
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}

fn folders(ui: &mut Ui, t: &Theme, app: &mut App, c: &Claude) {
    let mut all = app.home_folders.clone();
    // Folders outside the home folder come from `soroi-mcp remote folder add`.
    all.extend(c.folders.iter().filter(|f| !all.contains(f)).cloned().collect::<Vec<_>>());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for f in &all {
            let on = c.folders.contains(f);
            let label = f.strip_prefix(app.home()).unwrap_or(f).display().to_string();
            if parts::chip(ui, t, &label, on).clicked() {
                app.claude_do(&["folder", if on { "remove" } else { "add" }, &f.display().to_string()]);
            }
        }
    });
    ui.add_space(8.0);
}

fn tools(ui: &mut Ui, t: &Theme, app: &mut App, c: &Claude, tools: &[&Tool]) {
    if tools.is_empty() {
        return para(ui, t, "No installed app has such a tool.");
    }
    grid(ui, tools.len(), 300.0, 38.0, |ui, i, rect| {
        let tool = tools[i];
        let on = c.allowed.contains(&tool.name);
        let mut app_name = tool.app.clone();
        let caps = if app_name == "pdf" { 3 } else { 1 };
        app_name[..caps].make_ascii_uppercase();
        let p = ui.painter().clone();
        parts::text(&p, rect.min + vec2(0.0, 1.0), Align2::LEFT_TOP, &tool.title, W::SemiBold, 12.5, if on { t.text } else { t.subtle });
        let g = wrapped(ui, &app_name, W::Medium, 11.0, t.muted, rect.width());
        p.galley(rect.min + vec2(0.0, 19.0), g, t.muted);
        ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add_space(8.0);
            if parts::switch(ui, t, on).clicked() {
                app.claude_do(&[if on { "deny" } else { "allow" }, &tool.name]);
            }
        });
    });
}
