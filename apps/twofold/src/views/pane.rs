use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, PaintCallback, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};
use eframe::egui_glow::CallbackFn;

use super::copies;
use crate::app::{App, Placed, Status, side_color};
use crate::pages;
use crate::pictures::Picture;
use crate::review::{Login, Mark, Shows, Side, View};
use crate::theme::parts::{Icon, cut, icon_button, spinner, text, text_size, wrapped};
use crate::theme::{Theme, W, motion};

const BAR: f32 = 32.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, side: Side, r: Rect) {
    let (bar, body) = r.split_top_bottom_at_y(r.min.y + BAR);
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(body, CornerRadius::same(6), t.surface);
    let design = app.change().and_then(|c| c.design.clone()).filter(|_| app.design && side == Side::Before);
    let view = app.view_of(app.at, side).cloned();

    if let Some(file) = &design {
        app.halves[side as usize].shown = None;
        app.halves[side as usize].desk.show(None);
        head(
            ui,
            t,
            app,
            side,
            bar,
            "Design",
            &file.file_name().unwrap_or_default().to_string_lossy(),
            None,
            &Status::Ready,
            true,
        );
        picture(ui, t, app, side, body, file, &[]);
        return;
    }
    app.halves[side as usize].shown = None;
    let placed = app.place(&ctx, side, body);
    let status = app.status(&ctx, side);
    let mut address = view.as_ref().map(View::address).unwrap_or_default();
    if let (Some(placed), Some(Ok(pages))) = (placed, &app.halves[side as usize].pages)
        && let Some(page) = pages.get(placed.slot)
    {
        address = page.url.clone();
    }
    let shows_page = matches!(view.as_ref().map(|v| &v.shows), Some(Shows::Page(_)));
    let short = match view.as_ref().map(|v| &v.shows) {
        Some(Shows::Program(program)) => program.short(),
        Some(Shows::Picture(file)) => file.file_name().unwrap_or_default().to_string_lossy().into(),
        _ => pages::short(&address).into(),
    };
    let url = shows_page.then_some(address.as_str());
    head(ui, t, app, side, bar, side.label(), &short, url, &status, false);

    let Some(view) = view else {
        let words = if side == Side::Before { "This was not there before." } else { "This change took it away." };
        let words = if app.view_of(app.at, side.other()).is_none() { "Nothing on the screen changed." } else { words };
        text(ui.painter(), body.center(), Align2::CENTER_CENTER, words, W::Medium, 14.0, t.muted);
        return;
    };
    match (&view.shows, placed) {
        (Shows::Picture(file), _) if status == Status::Ready => picture(ui, t, app, side, body, file, &view.marks),
        (_, Some(placed)) if !matches!(status, Status::Broken(_)) => {
            window(ui, t, app, side, placed, &view.marks, &status)
        }
        _ => {}
    }
    match &status {
        Status::Loading => {
            spinner(ui.painter(), t, body.center(), 11.0, ctx.input(|i| i.time) as f32);
            ctx.request_repaint();
        }
        Status::Broken(words) => {
            let g = wrapped(ui.painter(), words, W::Medium, 13.5, t.subtle, (body.width() - 48.0).min(560.0), 14);
            ui.painter().galley(body.center() - g.size() / 2.0, g, t.subtle);
        }
        _ => {}
    }
    if !view.note.is_empty() {
        let g = wrapped(ui.painter(), &view.note, W::Medium, 12.5, t.text, (body.width() * 0.6).min(380.0), 6);
        let note =
            Rect::from_min_size(pos2(body.max.x - g.size().x - 34.0, body.min.y + 10.0), g.size() + vec2(24.0, 16.0));
        ui.painter().add(t.shadow_sm().as_shape(note, CornerRadius::same(8)));
        ui.painter().rect_filled(note, CornerRadius::same(8), t.overlay);
        ui.painter().galley(note.min + vec2(12.0, 8.0), g, t.text);
    }
}

#[allow(clippy::too_many_arguments)]
fn head(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    side: Side,
    r: Rect,
    name: &str,
    address: &str,
    url: Option<&str>,
    status: &Status,
    design: bool,
) {
    let p = ui.painter().clone();
    let focus = motion::toggle(ui.ctx(), Id::unique(("pane-focus", side as u8)), app.focus == Some(side));
    let color = if design { t.iris } else { side_color(t, side) };
    let y = r.center().y;
    let label = text_size(&p, name, W::Bold, 12.0);
    let tag = Rect::from_min_size(pos2(r.min.x, y - 11.0), vec2(label.x + 18.0, 22.0));
    p.rect_filled(tag, CornerRadius::same(6), color.gamma_multiply(0.22).lerp_to_gamma(color, focus));
    let ink = t.readable(color, t.base).lerp_to_gamma(t.on_accent(color), focus);
    text(&p, tag.center(), Align2::CENTER_CENTER, name, W::Bold, 12.0, ink);

    let mut right = r.max.x - 4.0;
    if app.focus == Some(side) {
        let hint = text(&p, pos2(right, y), Align2::RIGHT_CENTER, "Ctrl Alt to leave", W::Medium, 12.0, t.muted);
        right = hint.min.x - 12.0;
    }
    if *status == Status::Playing {
        let label = text(&p, pos2(right, y), Align2::RIGHT_CENTER, "Playing the steps", W::Medium, 12.0, t.subtle);
        spinner(&p, t, pos2(label.min.x - 13.0, y), 5.0, ui.input(|i| i.time) as f32);
        ui.ctx().request_repaint();
        right = label.min.x - 30.0;
    }
    if let Status::Doubt(words) = status {
        let width = text_size(&p, words, W::Medium, 12.0).x.min(r.width() * 0.5);
        let color = t.readable(t.gold, t.base);
        cut(&p, pos2(right - width, y), words, W::Medium, 12.0, color, width + 2.0);
        right -= width + 12.0;
    }
    if !design && let Some(login) = app.review.as_ref().and_then(|r| r.logins[side as usize].clone()) {
        right = chips(ui, t, app, side, right, y, &login);
    }
    let mut start = tag.max.x + 10.0;
    if let Some(url) = url {
        start = arrows(ui, t, app, side, pos2(tag.max.x + 6.0, y)) + 10.0;
        let width = text_size(&p, address, W::Mono, 12.0).x.min(right - start).max(0.0);
        let link = Rect::from_min_size(pos2(start, y - 11.0), vec2(width, 22.0));
        copies(ui, t, app, link, Id::unique(("address", side as u8)), "Address", url)
            .on_hover_text(format!("Copy {url}"));
    }
    cut(&p, pos2(start, y), address, W::Mono, 12.0, t.muted, right - start);
}

/// Back and forward in the page. Returns where they end.
fn arrows(ui: &mut Ui, t: &Theme, app: &mut App, side: Side, left: Pos2) -> f32 {
    let half = &app.halves[side as usize];
    let page = match (half.shown, &half.pages) {
        (Some(placed), Some(Ok(pages))) => pages.get(placed.slot),
        _ => None,
    };
    let (back, forward) = page.map_or((false, false), |p| (p.back, p.forward));
    let mut x = left.x;
    for (icon, on, by, hint) in [(Icon::Back, back, -1, "Back (B)"), (Icon::Forward, forward, 1, "Forward")] {
        let place = Rect::from_min_size(pos2(x, left.y - 12.0), vec2(24.0, 24.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt((hint, side as u8)).max_rect(place));
        if !on {
            ui.disable();
        }
        if icon_button(&mut ui, t, icon, 24.0).on_hover_text(hint).clicked() {
            app.turn_page(&app.sides_for(side), by);
        }
        x = place.max.x + 2.0;
    }
    x
}

/// The test login of this side. A click copies it.
fn chips(ui: &mut Ui, t: &Theme, app: &mut App, side: Side, mut right: f32, y: f32, login: &Login) -> f32 {
    let p = ui.painter().clone();
    for (what, value) in [("Password", &login.password), ("User", &login.user)] {
        if value.is_empty() {
            continue;
        }
        let size = text_size(&p, what, W::Medium, 12.0) + vec2(16.0, 6.0);
        let r = Rect::from_min_size(pos2(right - size.x, y - size.y / 2.0), size);
        let response =
            ui.interact(r, Id::unique((what, side as u8)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
        p.rect_filled(r, CornerRadius::same(6), t.overlay.lerp_to_gamma(t.hl_med, hover));
        text(&p, r.center(), Align2::CENTER_CENTER, what, W::Medium, 12.0, t.subtle.lerp_to_gamma(t.text, hover));
        let hint =
            if login.note.is_empty() { format!("Copy {value}") } else { format!("Copy {value}\n{}", login.note) };
        if response.on_hover_text(hint).clicked() {
            ui.ctx().copy_text(value.clone());
            app.say(format!("{what} copied."));
        }
        right = r.min.x - 6.0;
    }
    right - 6.0
}

/// The window of a page or a program, drawn by the graphics card.
fn window(ui: &mut Ui, t: &Theme, app: &mut App, side: Side, placed: Placed, marks: &[Mark], status: &Status) {
    let ctx = ui.ctx().clone();
    let half = &app.halves[side as usize];
    let (desk, canvas, size) = (half.desk.clone(), half.canvas.clone(), placed.size);
    let covered = *status == Status::Loading;
    let callback = CallbackFn::new(move |_, painter| {
        let quads = desk.quads();
        if let Ok(mut canvas) = canvas.lock() {
            // An empty page stays under the spinner.
            let quads = if covered { Vec::new() } else { quads };
            canvas.draw(painter.gl(), quads, (size.0 as f32, size.1 as f32));
        }
        desk.drawn();
    });
    ui.painter().add(PaintCallback { rect: placed.rect, callback: Arc::new(callback) });
    if covered {
        return;
    }
    let response = ui.interact(placed.rect, Id::unique(("window", side as u8)), Sense::click_and_drag());
    app.pane_mouse(&ctx, side, placed, &response);
    if app.settings.boxes {
        let place = |[x, y, w, h]: [f32; 4]| {
            Rect::from_min_size(placed.rect.min + vec2(x, y) * placed.zoom(), vec2(w, h) * placed.zoom())
        };
        boxes(ui.painter(), t, app, side, placed.rect, marks, place);
    }
}

fn picture(ui: &mut Ui, t: &Theme, app: &mut App, side: Side, body: Rect, file: &std::path::Path, marks: &[Mark]) {
    let ctx = ui.ctx().clone();
    let Picture::Ready(texture) = app.pictures.get(&ctx, file) else { return };
    let (id, size) = (texture.id(), texture.size_vec2());
    let ppp = ctx.pixels_per_point();
    // Small pictures keep their own size, so the pixels stay sharp.
    let fit = (body.width() / size.x).min(body.height() / size.y).min(1.0 / ppp);
    let whole = Rect::from_center_size(body.center(), size * fit);
    let shown = Rect::from_center_size(whole.center(), whole.size() * app.zoom.factor);
    let shown = shown.translate((pos2(0.5, 0.5) - app.zoom.center) * shown.size());
    let response = ui.interact(body, Id::unique(("picture", side as u8)), Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(body);
    p.image(id, shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    if app.settings.boxes {
        let zoom = shown.width() / size.x;
        let place = |[x, y, w, h]: [f32; 4]| Rect::from_min_size(shown.min + vec2(x, y) * zoom, vec2(w, h) * zoom);
        boxes(&p, t, app, side, shown, marks, place);
    }
    app.picture_mouse(&ctx, shown, &response);
    if app.zoom.factor > 1.0 {
        ctx.set_cursor_icon(if response.dragged() {
            CursorIcon::Grabbing
        } else if response.hovered() {
            CursorIcon::Grab
        } else {
            return;
        });
    }
}

/// The marked places, and what differs between two pictures without one.
fn boxes(p: &Painter, t: &Theme, app: &App, side: Side, whole: Rect, marks: &[Mark], place: impl Fn([f32; 4]) -> Rect) {
    let color = side_color(t, side);
    let named = marks.iter().any(|m| matches!(m, Mark::Area { label, .. } if !label.is_empty()));
    let title = app.change().map(|c| c.title.as_str()).unwrap_or_default();
    let mut first = true;
    for mark in marks {
        let Mark::Area { area, label } = mark else { continue };
        let label = if named {
            label
        } else if first {
            title
        } else {
            ""
        };
        first = false;
        outline(p, t, color, place(*area), whole, label);
    }
    if let Some(parts) = app.found.get(&app.at) {
        for [x, y, w, h] in parts {
            let at = whole.min + vec2(*x, *y) * whole.size();
            outline(p, t, color, Rect::from_min_size(at, vec2(*w, *h) * whole.size()), whole, "");
        }
    }
}

fn outline(p: &Painter, t: &Theme, color: Color32, r: Rect, whole: Rect, label: &str) {
    let r = r.expand(4.0).intersect(whole.expand(4.0));
    p.rect_stroke(r, CornerRadius::same(6), Stroke::new(4.0, color.gamma_multiply(0.2)), StrokeKind::Outside);
    p.rect_stroke(r, CornerRadius::same(6), Stroke::new(2.0, color), StrokeKind::Inside);
    if label.is_empty() {
        return;
    }
    let width = text_size(p, label, W::SemiBold, 12.0).x.min(340.0);
    let top = if r.min.y - 30.0 > p.clip_rect().min.y { r.min.y - 30.0 } else { r.max.y + 6.0 };
    let tag = Rect::from_min_size(pos2(r.min.x, top), vec2(width + 18.0, 24.0));
    p.rect_filled(tag, CornerRadius::same(6), color);
    cut(p, pos2(tag.min.x + 9.0, tag.center().y), label, W::SemiBold, 12.0, t.on_accent(color), width + 2.0);
}
