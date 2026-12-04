use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Frame, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::list::{state, tile};
use crate::app::App;
use crate::client::plan;
use crate::config::{Resolved, expand_home};
use crate::format;
use crate::model::{Host, Reach, Source};
use crate::settings::Client;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const LABEL_W: f32 = 156.0;
const ROW_H: f32 = 30.0;
/// Options with their own row in "Connection".
const SHOWN: [&str; 5] = ["HostName", "User", "Port", "IdentityFile", "ProxyJump"];

/// What a click in the pane asks for. The pane collects these and runs them after drawing.
enum Act {
    Copy(String),
    Connect,
    Pin,
    Edit,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let Some(h) = app.selected_host().cloned() else {
        let msg = if app.snap.as_ref().is_some_and(|s| !s.hosts.is_empty()) { "Select a host" } else { "" };
        parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, msg, W::Medium, 13.0, t.muted);
        return;
    };
    let mut acts = Vec::new();
    let inner = rect.shrink2(vec2(22.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        header(ui, t, app, &h, &mut acts);
        ui.add_space(14.0);
        ScrollArea::vertical().id_salt(("detail", &h.key)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            card(ui, t, app, &h, &mut acts);
            ui.add_space(20.0);
            connection(ui, t, app.demo, &h, &mut acts);
            others(ui, t, &h, &mut acts);
            footer(ui, t, app, &h, &mut acts);
            ui.add_space(12.0);
        });
    });

    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Copy(s) => app.copied(&ctx, &s),
            Act::Connect => app.connect_selected(&ctx),
            Act::Pin => app.toggle_pin(),
            Act::Edit => app.edit_selected(&ctx),
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, app: &App, h: &Host, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    let rect = Rect::from_min_size(pos2(row.min.x, row.center().y - 24.0), vec2(48.0, 48.0));
    tile(&p, t, rect, h);

    // The buttons draw first, so the name gets the room that is left.
    let x = rect.max.x + 14.0;
    let narrow = row.width() < 560.0;
    let area = Rect::from_min_max(pos2(x, row.min.y), row.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    if h.file.is_some()
        && parts::icon_button(&mut child, t, Icon::Edit, false).on_hover_text("Edit in the config (E)").clicked()
    {
        acts.push(Act::Edit);
    }
    let pinned = app.pinned(&h.key);
    let tip = if pinned { "Unpin (P)" } else { "Pin to the top (P)" };
    if parts::icon_button(&mut child, t, Icon::Pin, pinned).on_hover_text(tip).clicked() {
        acts.push(Act::Pin);
    }
    if parts::icon_button(&mut child, t, Icon::Copy, false).on_hover_text("Copy the ssh command (Ctrl C)").clicked() {
        acts.push(Act::Copy(h.command()));
    }
    let hint = (!narrow).then_some("Enter");
    let go = parts::button(&mut child, t, "Connect", Btn::Primary, Some(Icon::Terminal), hint);
    if go.on_hover_text(format!("Opens a terminal with {}", h.command())).clicked() {
        acts.push(Act::Connect);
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
    let g = line(&h.alias, W::Bold, 18.0, t.text);
    p.galley(pos2(x, row.center().y - 11.0 - g.size().y / 2.0), g, t.text);
    let sub = if h.note.is_empty() { h.source.label().to_string() } else { h.note.clone() };
    let g = line(&sub, W::Medium, 12.0, t.subtle);
    p.galley(pos2(x, row.center().y + 13.0 - g.size().y / 2.0), g, t.subtle);
}

/// The command in large type, and whether the host answers.
fn card(ui: &mut Ui, t: &Theme, app: &App, h: &Host, acts: &mut Vec<Act>) {
    let (c, word) = state(t, h, app.settings.check);
    let border = if matches!(h.probe.as_ref().map(|p| &p.reach), Some(Reach::Down(_))) { t.love } else { t.hl_med };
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
        let cmd = h.command();
        let cc = if resp.hovered() { t.iris } else { t.text };
        let ur = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, &cmd, W::MonoMedium, 17.0, cc);
        if resp.hovered() {
            parts::icon(&p, pos2(ur.max.x + 16.0, r.center().y), Icon::Copy, 13.0, t.subtle);
        }
        if resp.clicked() {
            acts.push(Act::Copy(cmd));
        }
        if !word.is_empty() {
            let w = parts::text_size(&p, &word, W::SemiBold, 11.0).x + 16.0;
            parts::tag(&p, t, pos2(r.max.x - w, r.center().y), &word, c, false);
        }
        let label = |ui: &mut Ui, s: &str, w: W, size: f32, c| {
            ui.add(Label::new(RichText::new(s).font(font(w, size)).color(c)).wrap().selectable(true));
        };
        let (head, sub) = answer(h, app.settings.check);
        if !head.is_empty() {
            label(ui, &head, W::SemiBold, 15.0, t.text);
        }
        if !sub.is_empty() {
            label(ui, &sub, W::Medium, 12.5, t.subtle);
        }
    });
}

/// A headline and a detail line about the last check.
fn answer(h: &Host, checking: bool) -> (String, String) {
    let port = if h.port == 22 { String::new() } else { format!(" on port {}", h.port) };
    match &h.probe {
        Some(p) => match &p.reach {
            Reach::Up => {
                let soft = match (p.software.is_empty(), p.os.is_empty()) {
                    (true, _) => "An SSH server".to_string(),
                    (false, true) => p.software.clone(),
                    (false, false) => format!("{} on {}", p.software, p.os),
                };
                (soft, format!("Answered in {} ms from {}{port}", p.ms, p.addr))
            }
            Reach::NotSsh => (
                "Something else answers".into(),
                format!("{} takes the connection{port} but sends no SSH banner", p.addr),
            ),
            Reach::Down(why) if why == "Offline" => ("Offline".into(), "Tailscale has not seen it lately".into()),
            Reach::Down(why) if why == "Unknown host" => {
                ("Unknown host".into(), format!("{} does not resolve to an address", h.hostname))
            }
            Reach::Down(why) if why == "Refused" => (
                "Refused".into(),
                format!(
                    "{} is up, but nothing listens{}",
                    h.hostname,
                    if port.is_empty() { " on port 22".into() } else { port }
                ),
            ),
            Reach::Down(_) => ("No answer".into(), format!("{}{port} did not answer within 4 seconds", h.hostname)),
        },
        None if !h.jump.is_empty() => {
            (format!("Through {}", h.jump), "Gangway checks only hosts it can reach directly".into())
        }
        None if h.proxy_command => {
            ("Through a proxy command".into(), "Gangway checks only hosts it can reach directly".into())
        }
        None if checking => (String::new(), "Checking the SSH port".into()),
        None => (String::new(), "Checks are off in the settings".into()),
    }
}

fn section_title(ui: &mut Ui, t: &Theme, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, title, W::SemiBold, 12.0, t.subtle);
    ui.painter().hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(4.0);
}

fn connection(ui: &mut Ui, t: &Theme, demo: bool, h: &Host, acts: &mut Vec<Act>) {
    section_title(ui, t, "Connection");
    info_row(ui, t, "Address", &h.hostname, Some(h.hostname.clone()), true, None, acts);
    let user = if h.user.is_empty() { format!("{} (yours)", plan::local_user()) } else { h.user.clone() };
    info_row(ui, t, "User", &user, None, false, None, acts);
    info_row(ui, t, "Port", &h.port.to_string(), None, true, None, acts);
    let keys: Vec<&str> = h.opts.iter().filter(|o| o.key == "IdentityFile").map(|o| o.value.as_str()).collect();
    if keys.is_empty() {
        info_row(ui, t, "Key", "Agent and the keys in ~/.ssh", None, false, None, acts);
    }
    for k in keys {
        let missing = !demo && !expand_home(k).is_file();
        let warn = missing.then_some("The file is missing");
        info_row(ui, t, "Key", k, Some(k.to_string()), true, warn, acts);
    }
    if !h.jump.is_empty() {
        info_row(ui, t, "Jump host", &h.jump, None, true, None, acts);
    }
    let known = if h.known { "Known" } else { "Not seen yet. You confirm it on the first connect." };
    info_row(ui, t, "Host key", known, None, false, None, acts);
    ui.add_space(20.0);
}

fn others(ui: &mut Ui, t: &Theme, h: &Host, acts: &mut Vec<Act>) {
    let rest: Vec<_> = h.opts.iter().filter(|o| !SHOWN.contains(&o.key.as_str())).collect();
    if rest.is_empty() {
        return;
    }
    section_title(ui, t, "Other options");
    for o in rest {
        info_row(ui, t, &o.key, &o.value, Some(format!("{} {}", o.key, o.value)), true, None, acts);
    }
    ui.add_space(20.0);
}

fn footer(ui: &mut Ui, t: &Theme, app: &App, h: &Host, acts: &mut Vec<Act>) {
    let label = |ui: &mut Ui, s: &str, c| {
        ui.add(Label::new(RichText::new(s).font(font(W::Medium, 12.0)).color(c)).wrap());
        ui.add_space(6.0);
    };
    let client = app.client();
    if client == Client::BuiltIn {
        let skipped = plan::skipped(&Resolved { opts: h.opts.clone() });
        let why = if app.has_ssh { "as the settings ask" } else { "because OpenSSH is not installed" };
        label(ui, &format!("Connects with the built-in client, {why}."), t.subtle);
        if !skipped.is_empty() {
            label(ui, &format!("It skips {}. Install OpenSSH for that.", skipped.join(", ")), t.gold);
        }
    } else {
        label(ui, "Connects with OpenSSH.", t.subtle);
    }
    match app.history.get(&h.key) {
        Some(at) => label(ui, &format!("Last connected {}.", format::ago(*at, format::now())), t.muted),
        None => label(ui, "Not connected from Gangway yet.", t.muted),
    }
    if let (Some(file), Source::Config) = (&h.file, h.source) {
        let text = format!("From {}, line {}", format::tilde(file), h.line);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Open it in your editor (E)");
        let c = if resp.hovered() { t.iris } else { t.muted };
        let tr = parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &text, W::Medium, 12.0, c);
        parts::icon(ui.painter(), pos2(tr.max.x + 12.0, r.center().y), Icon::Edit, 11.0, c);
        if resp.clicked() {
            acts.push(Act::Edit);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn info_row(
    ui: &mut Ui,
    t: &Theme,
    label: &str,
    value: &str,
    copy: Option<String>,
    mono: bool,
    warn: Option<&str>,
    acts: &mut Vec<Act>,
) {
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
    let c = if warn.is_some() { t.love } else { t.text };
    let mut job = LayoutJob::single_section(
        value.to_string(),
        TextFormat { font_id: font(if mono { W::Mono } else { W::Medium }, 12.5), color: c, ..Default::default() },
    );
    job.wrap = TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let truncated = g.size().x >= room - 1.0;
    let gw = g.size().x;
    p.galley(pos2(x, mid - g.size().y / 2.0), g, c);
    if let Some(w) = warn {
        let at = pos2(x + gw + 10.0, mid);
        parts::text(&p, at, Align2::LEFT_CENTER, w, W::Medium, 11.5, t.readable(t.love, t.surface));
    }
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
