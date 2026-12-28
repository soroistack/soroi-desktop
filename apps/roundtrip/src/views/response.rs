//! What came back, and what the description says can come back.

use std::ops::Range;
use std::rc::Rc;

use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Id, Label, Margin, Rect, RichText, ScrollArea, Sense, Ui, pos2, text::LayoutJob,
    vec2,
};

use super::{BAR_H, at, link, para, status_color};
use crate::app::{Act, App, At, Shown, Tab};
use crate::format::{ago, count, duration, now, reason, size};
use crate::json::{self, View};
use crate::model::Endpoint;
use crate::run::Problem;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

const SIZE: f32 = 12.5;

pub fn endpoint(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(e) = app.endpoint() else { return };
    let here = app.at.clone();
    let waits = app.running.as_ref().is_some_and(|r| Some(&r.at) == here.as_ref() && r.act == Act::Send);
    let shown = app.answer();
    panel(ui, t, app, &e, shown, waits);
}

pub fn step(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(f) = app.flow() else { return };
    let Some(s) = f.steps.get(app.step) else { return };
    let Some(e) = app.project.as_ref().and_then(|p| p.api.endpoint(&s.call)).cloned() else { return };
    let shown = app.flows.get_mut(&f.id).and_then(|l| l.get(app.step).cloned().flatten());
    let waits = app.running.as_ref().is_some_and(|r| r.act == Act::Flow && r.step == app.step);
    panel(ui, t, app, &e, shown, waits);
}

fn panel(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint, shown: Option<Rc<Shown>>, waits: bool) {
    let area = ui.max_rect();
    let bg = t.surface.lerp_to_gamma(t.base, 0.45);
    let bar = Rect::from_min_size(area.min, vec2(area.width(), BAR_H)).shrink2(vec2(20.0, 0.0));
    let p = ui.painter().clone();
    let y = bar.center().y;
    let flow = matches!(app.at, Some(At::Flow(_)));
    let mut right = bar.max.x;
    if flow {
        let label = "Open";
        let w = parts::text_size(&p, label, W::SemiBold, 12.5).x;
        let r = Rect::from_min_size(pos2(right - w, y - 10.0), vec2(w, 20.0));
        if at(ui, r, "open", |ui| link(ui, t, label, 12.5, W::SemiBold)).on_hover_text(e.key()).clicked() {
            app.select(At::Endpoint(e.key()));
            app.reveal = true;
        }
        right -= w + 14.0;
    }
    match (&shown, waits) {
        (_, true) => {
            let since = app.running.as_ref().map_or(0, |r| r.since.elapsed().as_millis() as u64);
            parts::spinner(&p, t, pos2(bar.min.x + 8.0, y), 6.0, ui.input(|i| i.time) as f32);
            let s = if since > 1000 { format!("Waiting, {}", duration(since)) } else { "Waiting".into() };
            parts::text(&p, pos2(bar.min.x + 24.0, y), Align2::LEFT_CENTER, &s, W::SemiBold, 13.0, t.subtle);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        (Some(s), _) => status(ui, t, s, Rect::from_min_max(bar.min, pos2(right, bar.max.y))),
        _ => {
            let s = if flow { e.title() } else { "Not sent yet" };
            parts::cut(&p, pos2(bar.min.x, y), s, W::SemiBold, 13.0, t.subtle, right - bar.min.x);
        }
    }
    let mut top = bar.max.y;
    let shown = shown.filter(|_| !waits);
    if let Some(s) = &shown {
        let row = Rect::from_min_size(pos2(bar.min.x, top - 8.0), vec2(bar.width(), 28.0));
        tabs(ui, t, app, s, row);
        top = row.max.y + 8.0;
    }
    let body = Rect::from_min_max(pos2(area.min.x + 20.0, top), pos2(area.max.x - 6.0, area.max.y));
    at(ui, body, ("answer", app.tab as u8), |ui| {
        ui.set_clip_rect(body.expand2(vec2(4.0, 0.0)));
        match (&shown, app.tab) {
            (Some(s), Tab::Answer) => answer(ui, t, app, e, s),
            (Some(s), Tab::Headers) => headers(ui, t, s),
            _ if waits && e.responses.is_empty() => {}
            _ => replies(ui, t, e, bg),
        }
    });
}

/// "201 Created", the time and the size, and whether that is what the case expects.
fn status(ui: &Ui, t: &Theme, s: &Shown, r: Rect) {
    let p = ui.painter();
    let y = r.center().y;
    let bg = t.surface;
    let Ok((_, a)) = &s.result else {
        parts::text(p, r.left_center(), Align2::LEFT_CENTER, "Not sent", W::Bold, 15.0, t.readable(t.love, bg));
        return;
    };
    let c = status_color(t, a.status, bg);
    let n = parts::text(p, r.left_center(), Align2::LEFT_CENTER, &a.status.to_string(), W::Bold, 17.0, c);
    let mut end = r.max.x;
    if let Some(want) = s.expect {
        let ok = want == a.status;
        let (ic, c) = if ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
        let word = if ok { "As expected".to_string() } else { format!("Expected {want}") };
        let c = t.readable(c, bg);
        let w = parts::text(p, pos2(end, y), Align2::RIGHT_CENTER, &word, W::SemiBold, 12.5, c);
        parts::icon(p, pos2(w.min.x - 12.0, y), ic, 13.0, c);
        end = w.min.x - 30.0;
    }
    let mut x = n.max.x + 8.0;
    let mut say = |s: &str, w: W, c| {
        let need = parts::text_size(p, s, w, 12.5).x;
        if !s.is_empty() && x + need <= end {
            x = parts::text(p, pos2(x, y + 0.5), Align2::LEFT_CENTER, s, w, 12.5, c).max.x + 12.0;
        }
    };
    say(reason(a.status), W::SemiBold, t.text);
    say(&duration(a.ms), W::Medium, t.subtle);
    say(&size(a.body.len()), W::Medium, t.subtle);
    if now() - s.at > 60 {
        say(&ago(s.at, now()), W::Medium, t.muted);
    }
}

fn tabs(ui: &mut Ui, t: &Theme, app: &mut App, s: &Shown, r: Rect) {
    let n = s.result.as_ref().map_or(0, |x| x.1.headers.len());
    let heads = if r.width() < 380.0 { "Headers".to_string() } else { format!("Headers {n}") };
    let mut x = r.min.x;
    for (tab, label) in [(Tab::Answer, "Answer"), (Tab::Headers, heads.as_str()), (Tab::Described, "Described")] {
        let w = parts::text_size(ui.painter(), label, W::SemiBold, 12.5).x;
        let b = Rect::from_min_size(pos2(x, r.min.y), vec2(w + 18.0, r.height()));
        let resp = ui.interact(b, Id::unique(("tab", tab as u8)), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let k = motion::toggle(ui.ctx(), resp.id.with("on"), app.tab == tab);
        let c = t.subtle.lerp_to_gamma(t.text, if resp.hovered() { 1.0 } else { k });
        ui.painter().rect_filled(b, CornerRadius::same(7), t.hl_med.gamma_multiply(k * 0.8));
        parts::text(ui.painter(), b.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.5, c);
        if resp.clicked() {
            app.tab = tab;
        }
        x = b.max.x + 2.0;
    }
    if app.tab == Tab::Answer && !s.view.text.is_empty() {
        let b = Rect::from_min_size(pos2(r.max.x - 28.0, r.min.y), vec2(28.0, 28.0));
        let resp = at(ui, b, "copy-answer", |ui| parts::icon_button(ui, t, Icon::Copy, 28.0));
        if resp.on_hover_text("Copy the answer").clicked() {
            app.copy(&s.view.text, "the answer");
        }
    }
}

fn answer(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint, s: &Shown) {
    let mut above = false;
    if let Err(problem) = &s.result {
        para(ui, &problem.to_string(), W::SemiBold, 14.0, t.text, 6);
        ui.add_space(6.0);
        let (hint, from) = match problem {
            Problem::Login(key, ..) => {
                ("Fill it in there. After that, every call signs in by itself.", app.api().endpoint(key).cloned())
            }
            Problem::Values(v) => match v.iter().find_map(|n| app.api().filler(n, &e.key()).cloned()) {
                Some(from) => {
                    ("Another endpoint gives it. Send that one first, or fill it in under Values.", Some(from))
                }
                None => ("Fill it in under Values on the page of the endpoint.", None),
            },
            Problem::Params(_) => ("Fill it in under Params.", None),
            _ => ("", None),
        };
        para(ui, hint, W::Medium, 13.0, t.subtle, 3);
        if let Some(from) = from {
            ui.add_space(12.0);
            let label = format!("Open {}", from.title());
            if parts::button(ui, t, &label, Btn::Secondary, None, None).clicked() {
                app.select(At::Endpoint(from.key()));
                app.reveal = true;
            }
        }
        above = true;
    }
    if s.status() == Some(401) && app.at == Some(At::Endpoint(e.key())) && app.can_sign_in(e) {
        if parts::button(ui, t, "Sign in again and send", Btn::Secondary, None, None).clicked() {
            app.sign_in_again();
        }
        above = true;
    }
    if !s.saved.is_empty() {
        let show = |(k, v): (&String, &serde_json::Value)| match is_secret(app, k) {
            true => k.clone(),
            false => format!("{k} = {}", crate::values::plain(v)),
        };
        let names: Vec<String> = s.saved.iter().map(show).collect();
        para(ui, &format!("Keeps {}", names.join(", ")), W::Medium, 12.5, t.readable(t.iris, t.surface), 2);
        above = true;
    }
    // A mistake in the form is the person's to fix. Everything else is for the agent.
    let own = matches!(s.result, Err(Problem::Values(_) | Problem::Login(..) | Problem::Params(_) | Problem::Body(_)));
    if !s.passed() && !own {
        ui.add_space(if above { 10.0 } else { 0.0 });
        let b = parts::button(ui, t, "Copy for your agent", Btn::Secondary, Some(Icon::Copy), None);
        if b.on_hover_text("The call and the answer, with a question to find out why").clicked() {
            let text = app.agent_text(e, s);
            app.copy(&text, "for your agent");
        }
        above = true;
    }
    if above {
        ui.add_space(14.0);
    }
    if s.result.as_ref().is_ok_and(|r| r.1.cut) {
        para(ui, "The answer is longer than 20 MB. This is the start of it.", W::Medium, 12.5, t.subtle, 2);
        ui.add_space(8.0);
    }
    if s.result.is_ok() && s.view.lines.is_empty() {
        para(ui, "The answer has no body.", W::Medium, 13.0, t.muted, 1);
    }
    lines(ui, t, &s.view);
}

fn is_secret(app: &App, name: &str) -> bool {
    app.project.as_ref().is_some_and(|p| p.api.values.iter().any(|v| v.name == name && v.secret))
}

/// The lines of an answer. Only the ones on the screen are laid out, so a big answer scrolls well.
fn lines(ui: &mut Ui, t: &Theme, v: &View) {
    let h = json::line_height(SIZE);
    ScrollArea::both().auto_shrink([false, false]).show_rows(ui, h, v.lines.len(), |ui, range: Range<usize>| {
        for l in &v.lines[range] {
            let mut job = LayoutJob::default();
            json::add(&mut job, if l.is_empty() { " " } else { l }, v.json, t, SIZE);
            ui.add(Label::new(job).extend().selectable(true));
        }
    });
}

fn headers(ui: &mut Ui, t: &Theme, s: &Shown) {
    let Ok((_, a)) = &s.result else { return };
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (k, v) in &a.headers {
            let w = ui.available_width() - 14.0;
            let name_w = (w * 0.4).min(200.0);
            let g = parts::wrapped(ui.painter(), v, W::Mono, 12.0, t.text, w - name_w, 12);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 10.0), Sense::hover());
            let left = pos2(r.min.x, r.min.y + 12.0);
            parts::cut(ui.painter(), left, k, W::Medium, 12.5, t.subtle, name_w - 10.0);
            let mut child = ui.new_child(
                eframe::egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(r.min.x + name_w, r.min.y + 5.0), vec2(w - name_w, g.size().y))),
            );
            child.add(Label::new(RichText::new(v).font(font(W::Mono, 12.0)).color(t.text)).wrap().selectable(true));
        }
    });
}

/// The answers the description knows.
fn replies(ui: &mut Ui, t: &Theme, e: &Endpoint, bg: eframe::egui::Color32) {
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width() - 14.0);
        if e.responses.is_empty() {
            para(ui, "The description has no answers for this endpoint.", W::Medium, 13.0, t.muted, 2);
        }
        for a in &e.responses {
            let w = ui.available_width();
            let about = if a.about.is_empty() { reason(a.status) } else { &a.about };
            let g = parts::wrapped(ui.painter(), about, W::Medium, 13.0, t.text, w - 48.0, 6);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(20.0) + 8.0), Sense::hover());
            let c = status_color(t, a.status, bg);
            let left = pos2(r.min.x, r.min.y + 9.0);
            parts::text(ui.painter(), left, Align2::LEFT_CENTER, &a.status.to_string(), W::Bold, 13.0, c);
            ui.painter().galley(pos2(r.min.x + 40.0, r.min.y), g, t.text);
            if let Some(v) = &a.example {
                sample(ui, t, &View::of(v));
            }
            ui.add_space(8.0);
        }
        ui.add_space(16.0);
    });
}

fn sample(ui: &mut Ui, t: &Theme, v: &View) {
    const MOST: usize = 40;
    let fill = t.base.lerp_to_gamma(t.hl_low, 0.5);
    eframe::egui::Frame::NONE.fill(fill).corner_radius(10).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut job = LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        for (i, l) in v.lines.iter().take(MOST).enumerate() {
            json::add(&mut job, &format!("{}{l}", if i > 0 { "\n" } else { "" }), v.json, t, 12.0);
        }
        ui.add(Label::new(job).selectable(true));
        if v.lines.len() > MOST {
            ui.add_space(4.0);
            para(ui, &format!("and {} more", count(v.lines.len() - MOST, "line")), W::Medium, 12.0, t.muted, 1);
        }
    });
    ui.add_space(6.0);
}
