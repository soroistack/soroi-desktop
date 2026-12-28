//! The input of a call: the address, the cases, the params, the body and the values.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Margin, Popup, Rect, Response, ScrollArea, Sense, TextEdit, Ui,
    pos2, vec2,
};

use super::{BAR_H, Field, at, entry, field, field_fill, heading, link, method_color, para};
use crate::app::{Act, App, At, Modal};
use crate::model::{BodyKind, Endpoint, Param};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};
use crate::{json, run, values};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(e) = app.endpoint() else { return };
    let area = ui.max_rect();
    let bar = Rect::from_min_size(area.min, vec2(area.width(), BAR_H));
    address(ui, t, app, &e, bar.shrink2(vec2(16.0, 10.0)));
    let body = Rect::from_min_max(pos2(area.min.x, bar.max.y), area.max);
    at(ui, body, "form", |ui| {
        ui.set_clip_rect(body);
        ScrollArea::vertical().id_salt(("form", e.key())).auto_shrink([false, false]).show(ui, |ui| {
            let r = ui.available_rect_before_wrap();
            let inner = Rect::from_min_max(pos2(r.min.x + 24.0, r.min.y), pos2(r.max.x - 24.0, r.max.y));
            let used = at(ui, inner, "page", |ui| {
                page(ui, t, app, &e);
                ui.min_rect()
            });
            ui.allocate_rect(used, Sense::hover());
            ui.add_space(24.0);
        });
    });
}

/// The server and a menu to change it.
pub fn server_button(ui: &mut Ui, t: &Theme, app: &mut App, left: f32, y: f32, room: f32) -> Rect {
    let s = app.server();
    let name = s.as_ref().map_or("Add a server", |s| s.name.as_str());
    let live = s.as_ref().is_some_and(|s| s.live);
    let p = ui.painter().clone();
    let g = crate::theme::layout::cut(&p, name, W::SemiBold, 12.0, t.text, room - 30.0);
    let r = Rect::from_min_size(pos2(left, y - 13.0), vec2(g.size().x + 30.0, 26.0));
    let resp = ui.interact(r, Id::unique("server"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if live { Theme::tint(t.love, 0.18 + 0.1 * hover) } else { t.hl_med.lerp_to_gamma(t.hl_high, hover) };
    p.rect_filled(r, CornerRadius::same(7), fill);
    let c = if live { t.readable(t.love, t.hl_med) } else { t.text };
    p.galley_with_override_text_color(pos2(r.min.x + 9.0, y - g.size().y / 2.0), g, c);
    parts::icon(&p, pos2(r.max.x - 12.0, y), Icon::Chevron, 11.0, c.gamma_multiply(0.7));
    let resp = match &s {
        Some(s) => resp.on_hover_text(format!("{} (Ctrl E)", s.url)),
        None => resp,
    };
    if s.is_none() {
        if resp.clicked() {
            app.open_servers();
        }
        return r;
    }
    let all = app.project.as_ref().map(|p| p.local.all_servers(&p.api)).unwrap_or_default();
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
        for x in all.iter().filter(|x| Some(&x.name) != s.as_ref().map(|s| &s.name)) {
            if entry(ui, &format!("{}   {}", x.name, crate::http::host(&x.url))) {
                app.use_server(&x.name);
            }
        }
        if entry(ui, "Servers\u{2026}") {
            app.open_servers();
        }
    });
    r
}

/// The big button that sends, or stops what runs.
pub fn go_button(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect, label: &str, act: Act) {
    let runs = app.running.is_some();
    let resp = ui.interact(r, Id::unique("go"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter().clone();
    let (fill, ink, ic, label) = if runs {
        (t.overlay.lerp_to_gamma(t.hl_med, 0.5 + 0.5 * hover), t.text, Icon::Stop, "Stop")
    } else {
        (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.iris), Icon::Play, label)
    };
    p.rect_filled(r, CornerRadius::same(10), fill);
    let w = parts::text_size(&p, label, W::SemiBold, 13.0).x + 20.0;
    let x = r.center().x - w / 2.0;
    parts::icon(&p, pos2(x + 6.0, r.center().y), ic, 12.0, ink);
    parts::text(&p, pos2(x + 20.0, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, ink);
    let resp = resp.on_hover_text(if runs { "Esc" } else { "Ctrl Enter" });
    if resp.clicked() {
        if runs { app.stop() } else { app.ask(act) }
    }
}

fn address(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint, r: Rect) {
    let go = Rect::from_min_max(pos2(r.max.x - 86.0, r.min.y), r.max);
    let bar = Rect::from_min_max(r.min, pos2(go.min.x - 8.0, r.max.y));
    let p = ui.painter().clone();
    p.rect_filled(bar, CornerRadius::same(10), t.hl_low.lerp_to_gamma(t.hl_med, 0.35));
    let y = bar.center().y;
    let c = method_color(t, &e.method, t.hl_low);
    let m = parts::text(&p, pos2(bar.min.x + 14.0, y), Align2::LEFT_CENTER, &e.method, W::MonoMedium, 12.5, c);
    let s = server_button(ui, t, app, m.max.x + 12.0, y, bar.width() * 0.4);
    let copy = Rect::from_center_size(pos2(bar.max.x - 20.0, y), vec2(28.0, 28.0));
    let url = run::address(e, &app.input, "", &app.values);
    let g = crate::theme::layout::cut(&p, &url, W::Mono, 13.0, t.text, copy.min.x - s.max.x - 16.0);
    p.galley(pos2(s.max.x + 10.0, y - g.size().y / 2.0), g, t.text);
    let resp = at(ui, copy, "curl", |ui| parts::icon_button(ui, t, Icon::Copy, 28.0));
    if resp.on_hover_text("Copy as curl (C)").clicked() {
        app.copy_curl();
    }
    go_button(ui, t, app, go, "Send", Act::Send);
}

fn page(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint) {
    ui.add_space(12.0);
    para(ui, e.title(), W::Bold, 20.0, t.text, 3);
    if !e.about.is_empty() {
        ui.add_space(6.0);
        para(ui, &e.about, W::Medium, 13.5, t.subtle.lerp_to_gamma(t.text, 0.3), 30);
    }
    if !e.source.is_empty() {
        ui.add_space(6.0);
        if link(ui, t, &e.source, 11.5, W::Mono).on_hover_text("Copy the place in the code").clicked() {
            app.copy(&e.source, "the place in the code");
        }
        let changed = app.project.as_ref().is_some_and(|p| p.changed.iter().any(|f| f == e.file()));
        if changed {
            ui.add_space(2.0);
            para(
                ui,
                "This file changed after the description was written.",
                W::Medium,
                12.0,
                t.readable(t.gold, t.base),
                2,
            );
        }
    }
    cases(ui, t, app, e);
    if !e.params.is_empty() {
        heading(ui, t, "Params", "");
        for p in &e.params {
            param(ui, t, app, e, p);
        }
    }
    if let Some(b) = &e.body {
        let kind = match b.kind {
            BodyKind::Json => "JSON",
            BodyKind::Form => "Sent as a form",
            BodyKind::Multipart => "Sent as a form with files. @/path/photo.jpg sends a file",
            BodyKind::Text => "Text",
        };
        heading(ui, t, "Body", kind);
        editor(ui, t, app, e, b.kind != BodyKind::Text);
        if !b.fields.is_empty() {
            ui.add_space(12.0);
            for f in &b.fields {
                let mut about = f.about.clone();
                if !f.options.is_empty() {
                    let all: Vec<String> = f.options.iter().map(values::plain).collect();
                    let sep = if about.is_empty() { "" } else { ". " };
                    about = format!("{about}{sep}{}", all.join(", "));
                }
                described(ui, t, &f.name, &f.kind, f.required, &about);
            }
        }
    }
    sign_in_and_values(ui, t, app, e);
}

/// One line of a field: its name, its type and what it is for.
fn described(ui: &mut Ui, t: &Theme, name: &str, kind: &str, required: bool, about: &str) {
    let w = ui.available_width();
    let p = ui.painter().clone();
    let name_w = (w * 0.42).min(230.0);
    let g = parts::wrapped(&p, about, W::Medium, 12.5, t.subtle, w - name_w - 12.0, 4);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(16.0) + 8.0), Sense::hover());
    let y = r.min.y + 12.0;
    let n = parts::cut(&p, pos2(r.min.x, y), name, W::Mono, 12.0, t.text, name_w - 8.0);
    let kind = if required { kind.to_string() } else { format!("{kind}?") };
    let room = name_w - n.width() - 12.0;
    if room > 24.0 {
        parts::cut(&p, pos2(n.max.x + 8.0, y + 0.5), &kind, W::Medium, 11.5, t.muted, room);
    }
    p.galley(pos2(r.min.x + name_w + 12.0, r.min.y + 4.0), g, t.subtle);
}

fn cases(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint) {
    let list = app.cases(e);
    let edited = app.case.is_none() && !list.is_empty();
    if list.is_empty() && app.answer().is_none() {
        return;
    }
    heading(ui, t, "Cases", "");
    let key = e.key();
    let mut pick = None;
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (c, own) in &list {
            let on = app.case.as_ref() == Some(&c.name);
            let resp = chip(ui, t, &c.name, on, app.passed(&key, &c.name));
            let tip = if c.about.is_empty() { format!("Expects {}", c.expect) } else { c.about.clone() };
            let resp = resp.on_hover_text(tip);
            if resp.clicked() {
                pick = Some(c.name.clone());
            }
            if *own {
                resp.context_menu(|ui| {
                    if entry(ui, "Remove this case") {
                        remove = Some(c.name.clone());
                    }
                });
            }
        }
        if edited || list.is_empty() {
            let r = chip(ui, t, "Save this input", false, None);
            if r.on_hover_text("Keeps what is in the form as a case of your own").clicked() {
                app.modal = Some(Modal::SaveCase { name: String::new() });
            }
        }
    });
    if list.len() > 1 {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let runs = app.running.as_ref().is_some_and(|r| r.act == Act::Cases);
            if link(ui, t, if runs { "Sending\u{2026}" } else { "Send all" }, 12.5, W::SemiBold).clicked() && !runs {
                app.ask(Act::Cases);
            }
            let marks: Vec<bool> = list.iter().filter_map(|c| app.passed(&key, &c.0.name)).collect();
            if !marks.is_empty() {
                let ok = marks.iter().filter(|m| **m).count();
                let s = format!("{ok} of {} as expected", marks.len());
                let ts = parts::text_size(ui.painter(), &s, W::Medium, 12.5);
                let (r, _) = ui.allocate_exact_size(ts, Sense::hover());
                let c = if ok == marks.len() { t.foam } else { t.love };
                let c = t.readable(c, t.base);
                parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &s, W::Medium, 12.5, c);
            }
        });
    }
    if let Some(n) = pick {
        app.pick_case(&n);
    }
    if let Some(n) = remove {
        app.remove_case(&n);
    }
}

fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool, mark: Option<bool>) -> Response {
    let p = ui.painter().clone();
    let g = crate::theme::layout::cut(&p, label, W::Medium, 12.5, t.text, ui.available_width().max(160.0) - 40.0);
    let mw = if mark.is_some() { 18.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0 + mw, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if on { Theme::tint(t.iris, 0.24) } else { t.hl_low.lerp_to_gamma(t.hl_med, 0.35 + 0.5 * hover) };
    p.rect_filled(r, CornerRadius::same(8), fill);
    if let Some(ok) = mark {
        let (ic, c) = if ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
        parts::icon(&p, pos2(r.min.x + 17.0, r.center().y), ic, 12.0, t.readable(c, t.base));
    }
    p.galley(pos2(r.min.x + 11.0 + mw, r.center().y - g.size().y / 2.0), g, t.text);
    resp
}

/// The two columns of a form row: a name and a field. In a narrow page the field goes under the name.
fn form_row(ui: &mut Ui, about: &str, t: &Theme) -> (Rect, Rect) {
    let w = ui.available_width();
    let narrow = w < 380.0;
    let name_w = if narrow { w } else { (w * 0.34).min(190.0) };
    let field_w = if narrow { w } else { w - name_w - 12.0 };
    let g = (!about.is_empty()).then(|| parts::wrapped(ui.painter(), about, W::Medium, 12.0, t.muted, field_w, 4));
    let below = g.as_ref().map_or(0.0, |g| g.size().y + 5.0);
    let top = if narrow { 24.0 } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(vec2(w, top + 34.0 + below + 8.0), Sense::hover());
    let name = Rect::from_min_size(r.min, vec2(name_w, if narrow { 24.0 } else { 34.0 }));
    let left = if narrow { r.min.x } else { name.max.x + 12.0 };
    let field = Rect::from_min_size(pos2(left, r.min.y + top), vec2(field_w, 34.0));
    if let Some(g) = g {
        ui.painter().galley(pos2(left + 2.0, field.max.y + 5.0), g, t.muted);
    }
    (name, field)
}

fn param(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint, p: &Param) {
    let (name, r) = form_row(ui, &p.about, t);
    let paint = ui.painter().clone();
    let n = parts::cut(&paint, name.left_center(), &p.name, W::Mono, 12.5, t.text, name.width() - 8.0);
    let kind = if p.required { p.kind.clone() } else { format!("{}?", p.kind) };
    if name.max.x - n.max.x > 40.0 {
        let at = pos2(n.max.x + 8.0, n.center().y + 0.5);
        parts::cut(&paint, at, &kind, W::Medium, 11.5, t.muted, name.max.x - n.max.x - 12.0);
    }
    let example = p.example.as_ref().map(values::plain).unwrap_or_default();
    let hint = if p.required {
        "Needed".into()
    } else if example.is_empty() {
        "Not sent".into()
    } else {
        format!("Not sent. Like {example}")
    };
    let picks: Vec<String> = match p.options.is_empty() && p.kind == "boolean" {
        true => vec!["true".into(), "false".into()],
        false => p.options.iter().map(values::plain).collect(),
    };
    let id = Id::unique(("param", e.key(), &p.name));
    let mut text = app.input.params.get(&p.name).cloned().unwrap_or_default();
    let right = if picks.is_empty() { 0.0 } else { 20.0 };
    let f = Field { hint: &hint, mono: true, right, ..Field::default() };
    let mut changed = field(ui, t, r, id, &mut text, f).changed();
    if !picks.is_empty() {
        let b = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(26.0, 26.0));
        let resp = at(ui, b, ("pick", &p.name), |ui| parts::icon_button(ui, t, Icon::Chevron, 26.0));
        Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
            for o in &picks {
                if entry(ui, o) {
                    (text, changed) = (o.clone(), true);
                }
            }
            if !p.required && !text.is_empty() && entry(ui, "Do not send it") {
                (text, changed) = (String::new(), true);
            }
        });
    }
    if changed {
        app.input.params.insert(p.name.clone(), text);
        app.edited();
    }
}

fn editor(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint, is_json: bool) {
    let id = Id::unique(("body", e.key()));
    let fill = field_fill(ui, t, id);
    let t2 = *t;
    let mut layouter = move |ui: &Ui, text: &dyn eframe::egui::TextBuffer, width: f32| {
        let job = json::job(text.as_str(), is_json, &t2, 12.5, width);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let resp =
        eframe::egui::Frame::NONE.fill(fill).corner_radius(10).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
            ui.add(
                TextEdit::multiline(&mut app.input.body)
                    .id(id)
                    .frame(eframe::egui::Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .lock_focus(true)
                    .layouter(&mut layouter),
            )
        });
    if resp.inner.changed() {
        app.edited();
    }
    if is_json
        && !app.input.body.trim().is_empty()
        && let Some(e) = run::json_error(&app.input.body, &app.values)
    {
        ui.add_space(6.0);
        para(ui, &e, W::Medium, 12.5, t.readable(t.love, t.base), 2);
    }
}

fn sign_in_and_values(ui: &mut Ui, t: &Theme, app: &mut App, e: &Endpoint) {
    let Some(p) = &app.project else { return };
    let names = app.input.uses(&p.api);
    let has_headers = !p.api.headers.is_empty() && (e.auth || app.input.auth);
    if names.is_empty() && !has_headers {
        return;
    }
    let rows: Vec<_> = names
        .into_iter()
        .map(|n| {
            let info = p.api.values.iter().find(|v| v.name == n);
            let from = p.api.filler(&n, &e.key()).map(|e| (e.key(), e.title().to_string()));
            (n, info.map(|i| i.about.clone()).unwrap_or_default(), info.is_some_and(|i| i.secret), from)
        })
        .collect();
    let server = app.server().map(|s| format!("On {}. They stay on this computer", s.name)).unwrap_or_default();
    heading(ui, t, "Values", &server);
    if has_headers && parts::check(ui, t, app.input.auth, "Signed in") {
        app.input.auth = !app.input.auth;
        app.edited();
    }
    if has_headers && !rows.is_empty() {
        ui.add_space(8.0);
    }
    for (name, about, secret, from) in rows {
        let (label, r) = form_row(ui, &about, t);
        let mut text = app.values.get(&name).map(values::plain).unwrap_or_default();
        let empty = text.is_empty();
        let c = if empty { t.readable(t.gold, t.base) } else { t.text };
        parts::cut(ui.painter(), label.left_center(), &name, W::Mono, 12.5, c, label.width());
        let fill = from.filter(|_| empty);
        let label = fill.as_ref().map(|f| format!("Open {}", f.1)).unwrap_or_default();
        let bw = if fill.is_some() {
            (parts::text_size(ui.painter(), &label, W::SemiBold, 12.0).x + 24.0).min(r.width() * 0.6)
        } else {
            0.0
        };
        let id = Id::unique(("value", &name));
        let f = Field { hint: "Not set", mono: true, secret, right: bw, ..Field::default() };
        if field(ui, t, r, id, &mut text, f).changed() {
            app.set_value(&name, &text);
        }
        if let Some((key, _)) = fill {
            let b = Rect::from_min_max(pos2(r.max.x - bw - 3.0, r.min.y + 3.0), r.max - vec2(3.0, 3.0));
            if small(ui, t, b, &label).clicked() {
                app.select(At::Endpoint(key));
                app.reveal = true;
            }
        }
    }
}

/// A button inside a field.
fn small(ui: &mut Ui, t: &Theme, r: Rect, label: &str) -> Response {
    let resp = ui.interact(r, Id::unique(("small", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill: Color32 = t.hl_med.lerp_to_gamma(t.hl_high, 0.4 + 0.6 * hover);
    ui.painter().rect_filled(r, CornerRadius::same(6), fill);
    parts::cut(ui.painter(), pos2(r.min.x + 10.0, r.center().y), label, W::SemiBold, 12.0, t.text, r.width() - 18.0);
    resp
}
