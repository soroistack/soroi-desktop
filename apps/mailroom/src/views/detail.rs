use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Label, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2,
    vec2,
};

use crate::app::{App, Tab};
use crate::format;
use crate::preview::Preview;
use crate::store::{Addr, Mail};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const LABEL_W: f32 = 74.0;
/// A pane lower than this scrolls as a whole, and the mail gets `LOW_BODY` in it.
const LOW: f32 = 380.0;
const LOW_BODY: f32 = 300.0;
/// Longer sources are cut in the window. The browser view and the API keep all of it.
const MAX_SHOWN: usize = 300_000;

/// What a click asks for. The pane collects these and runs them after drawing.
enum Act {
    Browser,
    Read,
    Delete,
    Open(usize),
    Save(usize),
    Copy(String, &'static str),
    Link(String),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink2(vec2(24.0, 20.0));
    let mut acts = Vec::new();
    let Some(m) = app.open.take() else {
        if app.loaded && app.mails.is_empty() {
            ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| setup(ui, t, app, &mut acts));
        }
        run(ui, app, acts);
        return;
    };
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        if inner.height() < LOW {
            ScrollArea::vertical().id_salt(("mail", &m.summary.id)).auto_shrink([false, false]).show(ui, |ui| {
                mail(ui, t, app, &m, LOW_BODY, &mut acts);
            });
        } else {
            mail(ui, t, app, &m, f32::INFINITY, &mut acts);
        }
    });
    app.open = Some(m);
    run(ui, app, acts);
}

fn mail(ui: &mut Ui, t: &Theme, app: &mut App, m: &Mail, body_h: f32, acts: &mut Vec<Act>) {
    header(ui, t, m, acts);
    ui.add_space(14.0);
    let files: Vec<_> = m.files().cloned().collect();
    if !files.is_empty() {
        attachments(ui, t, &files, acts);
        ui.add_space(14.0);
    }
    tabs(ui, t, app, m);
    ui.add_space(12.0);
    let width = ui.available_width();
    let scroll = ScrollArea::both().id_salt(("body", &m.summary.id, app.tab as u8));
    scroll.max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
        if app.tab == Tab::Preview && m.html.is_some() {
            preview(ui, app, m, width, acts);
        } else {
            body(ui, t, app.tab, m);
        }
        ui.add_space(12.0);
    });
}

fn run(ui: &Ui, app: &mut App, acts: Vec<Act>) {
    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Browser => app.open_in_browser(),
            Act::Read => app.toggle_read(),
            Act::Delete => app.delete_selected(),
            Act::Open(id) => app.open_part(id),
            Act::Save(id) => app.save_part(id),
            Act::Copy(text, label) => app.copied(&ctx, &text, label),
            Act::Link(url) => app.open_link(&url),
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, m: &Mail, acts: &mut Vec<Act>) {
    let s = &m.summary;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if parts::button(ui, t, "Delete", Btn::Secondary, Some(Icon::Trash), Some("D")).clicked() {
            acts.push(Act::Delete);
        }
        let read = if s.read { "Mark unread" } else { "Mark read" };
        if parts::button(ui, t, read, Btn::Secondary, Some(Icon::Mail), Some("U")).clicked() {
            acts.push(Act::Read);
        }
        if parts::button(ui, t, "Open in browser", Btn::Primary, Some(Icon::Open), Some("Enter")).clicked() {
            acts.push(Act::Browser);
        }
    });
    ui.add_space(12.0);
    let subject = if s.subject.is_empty() { "(no subject)" } else { s.subject.as_str() };
    ui.add(Label::new(RichText::new(subject).font(font(W::Bold, 19.0)).color(t.text)).wrap().selectable(true));
    ui.add_space(10.0);
    people(ui, t, "From", std::slice::from_ref(&s.from), acts);
    people(ui, t, "To", &s.to, acts);
    people(ui, t, "Cc", &s.cc, acts);
    people(ui, t, "Bcc", &s.bcc, acts);
    people(ui, t, "Reply to", &s.reply_to, acts);
    let mut when = format::long_time(s.received);
    when.push_str(&format!(" \u{00b7} {}", format::bytes(s.size)));
    row(ui, t, "Received", &when);
}

fn row(ui: &mut Ui, t: &Theme, label: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 20.0), Sense::hover());
        parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
        ui.add(Label::new(RichText::new(value).font(font(W::Medium, 12.5)).color(t.subtle)).wrap().selectable(true));
    });
    ui.add_space(3.0);
}

/// One row per header field. A click on an address copies it.
fn people(ui: &mut Ui, t: &Theme, label: &str, list: &[Addr], acts: &mut Vec<Act>) {
    if list.is_empty() || list.iter().all(|a| a.address.is_empty() && a.name.is_empty()) {
        return;
    }
    let room = ui.available_width() - LABEL_W - 8.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 20.0), Sense::hover());
        parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
        for (i, a) in list.iter().enumerate() {
            let p = ui.painter().clone();
            let name = if a.name.is_empty() { a.address.clone() } else { a.name.clone() };
            let addr = if a.name.is_empty() { String::new() } else { format!(" <{}>", a.address) };
            let comma = if i + 1 < list.len() { "," } else { "" };
            let name = layout::cut(&p, &name, W::SemiBold, 12.5, t.text, room);
            let left = room - name.size().x;
            let addr = layout::cut(&p, &format!("{addr}{comma}"), W::Medium, 12.5, t.subtle, left);
            let size = vec2(name.size().x + addr.size().x + 8.0, 20.0);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy the address");
            if resp.hovered() {
                p.rect_filled(r.expand2(vec2(3.0, 0.0)), CornerRadius::same(4), t.overlay);
            }
            let n = Align2::LEFT_CENTER.anchor_size(r.left_center(), name.size());
            p.galley(n.min, name, t.text);
            p.galley(Align2::LEFT_CENTER.anchor_size(n.right_center(), addr.size()).min, addr, t.subtle);
            if resp.clicked() {
                acts.push(Act::Copy(a.address.clone(), "the address"));
            }
        }
    });
    ui.add_space(3.0);
}

fn attachments(ui: &mut Ui, t: &Theme, files: &[crate::store::Part], acts: &mut Vec<Act>) {
    let room = ui.available_width();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for f in files {
            let p = ui.painter().clone();
            let size = format::bytes(f.size as u64);
            let ss = parts::text_size(&p, &size, W::Medium, 11.0);
            let rest = 12.0 + 18.0 + 8.0 + ss.x + 8.0 + 26.0;
            let name = layout::cut(&p, &f.name, W::SemiBold, 12.0, t.text, room - rest);
            let w = rest + name.size().x;
            let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
            let main = Rect::from_min_max(r.min, pos2(r.max.x - 30.0, r.max.y));
            let save = Rect::from_min_max(pos2(r.max.x - 30.0, r.min.y), r.max);
            let open = ui.interact(main, ui.scope_id().with(("open", f.id)), Sense::click());
            let open = open.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Open");
            let dl = ui.interact(save, ui.scope_id().with(("save", f.id)), Sense::click());
            let dl = dl.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Save to Downloads");
            let hover = open.hovered() || dl.hovered();
            p.rect_filled(r, CornerRadius::same(8), if hover { t.hl_med } else { t.overlay });
            parts::icon(&p, pos2(r.min.x + 19.0, r.center().y), Icon::Clip, 13.0, t.subtle);
            let n = Align2::LEFT_CENTER.anchor_size(pos2(r.min.x + 30.0, r.center().y), name.size());
            p.galley(n.min, name, t.text);
            parts::text(
                &p,
                pos2(n.max.x + 8.0, r.center().y + 0.5),
                Align2::LEFT_CENTER,
                &size,
                W::Medium,
                11.0,
                t.muted,
            );
            let dc = if dl.hovered() { t.text } else { t.subtle };
            parts::icon(&p, save.center(), Icon::Download, 13.0, dc);
            if open.clicked() {
                acts.push(Act::Open(f.id));
            }
            if dl.clicked() {
                acts.push(Act::Save(f.id));
            }
        }
    });
}

/// Text, HTML, headers and source as one row of tabs. The active one gets a brighter fill.
fn tabs(ui: &mut Ui, t: &Theme, app: &mut App, m: &Mail) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            let p = ui.painter().clone();
            let label = tab.label();
            let ts = parts::text_size(&p, label, W::SemiBold, 12.5);
            let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 38.0, 30.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let on = app.tab == tab;
            let dim = matches!(tab, Tab::Html | Tab::Preview) && m.html.is_none();
            if on {
                p.rect_filled(r, CornerRadius::same(7), t.hl_med);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(7), t.overlay);
            }
            let c = if on {
                t.text
            } else if dim {
                t.muted
            } else {
                t.subtle
            };
            parts::text(&p, pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.5, c);
            let k = (i + 1).to_string();
            parts::text(&p, pos2(r.max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, &k, W::MonoMedium, 10.0, t.muted);
            if resp.clicked() {
                app.tab = tab;
            }
        }
    });
}

fn mono(ui: &mut Ui, t: &Theme, s: &str) {
    let cut = s.len() > MAX_SHOWN;
    let mut end = MAX_SHOWN.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    ui.add(Label::new(RichText::new(&s[..end]).font(font(W::Mono, 12.0)).color(t.text)).selectable(true).extend());
    if cut {
        ui.add_space(8.0);
        ui.label(
            RichText::new("The rest is cut here. Open in browser shows all of it.")
                .font(font(W::Medium, 12.0))
                .color(t.muted),
        );
    }
}

/// The HTML part as the reader sees it. A click on a link opens it in the browser.
fn preview(ui: &mut Ui, app: &mut App, m: &Mail, width: f32, acts: &mut Vec<Act>) {
    if app.preview.as_ref().is_none_or(|p| p.id != m.summary.id) {
        let html = m.html_page().unwrap_or_default();
        app.preview = Some(Preview::new(ui.ctx(), &m.summary.id, html));
    }
    if let Some(url) = app.preview.as_mut().and_then(|p| p.show(ui, width)) {
        acts.push(Act::Link(url));
    }
}

fn body(ui: &mut Ui, t: &Theme, tab: Tab, m: &Mail) {
    match tab {
        Tab::Preview | Tab::Text => {
            let text = m.readable();
            if text.trim().is_empty() {
                ui.label(RichText::new("This mail has no text.").font(font(W::Medium, 13.0)).color(t.muted));
                return;
            }
            let note = if m.text.trim().is_empty() && m.html.is_some() {
                Some("Made from the HTML part.")
            } else if tab == Tab::Text && crate::store::looks_like_html(&m.text) {
                Some("The text part holds HTML code. Mail apps that show text show this code.")
            } else {
                None
            };
            if let Some(n) = note {
                ui.label(RichText::new(n).font(font(W::Medium, 11.5)).color(t.muted));
                ui.add_space(8.0);
            }
            let text: String = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
            ui.add(
                Label::new(RichText::new(text.trim()).font(font(W::Medium, 13.5)).color(t.text))
                    .wrap()
                    .selectable(true),
            );
        }
        Tab::Html => match &m.html {
            Some(h) => mono(ui, t, h),
            None => {
                ui.label(RichText::new("This mail has no HTML part.").font(font(W::Medium, 13.0)).color(t.muted));
            }
        },
        Tab::Headers => {
            for (k, v) in &m.headers {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (r, _) = ui.allocate_exact_size(vec2(170.0, 18.0), Sense::hover());
                    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, k, W::MonoMedium, 12.0, t.subtle);
                    ui.add(
                        Label::new(RichText::new(v).font(font(W::Mono, 12.0)).color(t.text)).wrap().selectable(true),
                    );
                });
                ui.add_space(4.0);
            }
        }
        Tab::Raw => mono(ui, t, &String::from_utf8_lossy(&m.raw)),
    }
}

/// Shown before the first mail: what to put in an app's settings.
fn setup(ui: &mut Ui, t: &Theme, app: &App, acts: &mut Vec<Act>) {
    let s = &app.settings;
    ui.add_space(8.0);
    ui.label(RichText::new("Send your app's mail here").font(font(W::Bold, 19.0)).color(t.text));
    ui.add_space(6.0);
    ui.add(
        Label::new(
            RichText::new("Mailroom keeps every mail it gets and sends none of them on. Point the app's SMTP settings at it. Any user name and password work.")
                .font(font(W::Medium, 13.0))
                .color(t.subtle),
        )
        .wrap(),
    );
    ui.add_space(16.0);
    snippet(ui, t, "Mail server URL", &s.smtp_url(), acts);
    if !s.http.is_empty() {
        let api = format!("http://{}/api/v1/message/latest", s.http);
        snippet(ui, t, "Newest mail as JSON, for tests (Mailpit API)", &api, acts);
    }
}

fn snippet(ui: &mut Ui, t: &Theme, label: &str, code: &str, acts: &mut Vec<Act>) {
    ui.label(RichText::new(label).font(font(W::SemiBold, 12.0)).color(t.muted));
    ui.add_space(6.0);
    let p = ui.painter().clone();
    let lines = code.lines().count().max(1) as f32;
    let w = ui.available_width().min(520.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0 + lines * 18.0), Sense::hover());
    p.rect_filled(r, CornerRadius::same(8), t.overlay);
    for (i, l) in code.lines().enumerate() {
        let at = pos2(r.min.x + 14.0, r.min.y + 19.0 + i as f32 * 18.0);
        parts::text(&p, at, Align2::LEFT_CENTER, l, W::Mono, 12.5, t.text);
    }
    let b = Rect::from_center_size(pos2(r.max.x - 22.0, r.min.y + 19.0), vec2(28.0, 28.0));
    let resp = ui.interact(b, ui.scope_id().with(("copy", label)), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy");
    if resp.hovered() {
        p.rect_filled(b, CornerRadius::same(6), t.hl_med);
    }
    parts::icon(&p, b.center(), Icon::Copy, 14.0, if resp.hovered() { t.text } else { t.subtle });
    if resp.clicked() {
        acts.push(Act::Copy(code.to_string(), "the settings"));
    }
    ui.add_space(16.0);
}
