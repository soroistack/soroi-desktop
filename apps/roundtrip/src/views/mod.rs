mod flow;
pub mod modal;
mod request;
mod response;
mod sidebar;
pub mod theme_menu;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Margin, Rect, Response, RichText, Sense, TextEdit, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::{App, At, Modal};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

/// The bar with the address over the request, and the status over the answer.
const BAR_H: f32 = 60.0;
const HINTS_H: f32 = 32.0;
const HEAD_H: f32 = 64.0;
/// Below this width the list takes turns with the page.
const NARROW: f32 = 760.0;
/// Below this width the answer goes under the request.
const SPLIT: f32 = 800.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    if app.project.is_none() {
        return welcome(ui, t, app, rect);
    }
    let narrow = rect.width() < NARROW;
    app.list_open |= app.focus_search && narrow;
    let side = if !narrow {
        Rect::from_min_size(rect.min, vec2(if rect.width() < 1240.0 { 232.0 } else { 264.0 }, rect.height()))
    } else if app.list_open {
        rect
    } else {
        Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H))
    };
    ui.painter().rect_filled(side, CornerRadius::ZERO, t.surface);
    at(ui, side, "side", |ui| sidebar::show(ui, t, app, narrow));
    if narrow && app.list_open {
        return;
    }
    let main = Rect::from_min_max(if narrow { side.left_bottom() } else { side.right_top() }, rect.max);
    if let Some(e) = &app.broken {
        return note(ui, t, main, "This project cannot be read", e);
    }
    let (left, right) = if main.width() >= SPLIT {
        main.split_left_right_at_fraction(0.54)
    } else {
        main.split_top_bottom_at_fraction(0.52)
    };
    ui.painter().rect_filled(right, CornerRadius::ZERO, t.surface.lerp_to_gamma(t.base, 0.45));
    let hints_h = if narrow || main.width() < SPLIT { 0.0 } else { HINTS_H };
    let page = Rect::from_min_max(left.min, pos2(left.max.x, left.max.y - hints_h));
    match &app.at {
        Some(At::Endpoint(_)) => {
            at(ui, page, "request", |ui| request::show(ui, t, app));
            at(ui, right, "response", |ui| response::endpoint(ui, t, app));
        }
        Some(At::Flow(_)) => {
            at(ui, page, "flow", |ui| flow::show(ui, t, app));
            at(ui, right, "response", |ui| response::step(ui, t, app));
        }
        None => note(ui, t, main, "No endpoints yet", "Your agent adds them. This page follows by itself."),
    }
    if hints_h > 0.0 {
        let hints = Rect::from_min_max(pos2(left.min.x + 24.0, page.max.y), pos2(left.max.x - 12.0, left.max.y));
        let flow = matches!(app.at, Some(At::Flow(_)));
        let list: &[(&str, &str)] = if flow {
            &[
                ("Ctrl Enter", "Run"),
                ("\u{2190}\u{2192}", "Step"),
                ("\u{2191}\u{2193}", "Move"),
                ("/", "Search"),
                ("?", "Keys"),
            ]
        } else if app.endpoint().is_some_and(|e| app.cases(&e).is_empty()) {
            &[("Ctrl Enter", "Send"), ("c", "Curl"), ("/", "Search"), ("?", "Keys")]
        } else {
            &[
                ("Ctrl Enter", "Send"),
                ("a", "All cases"),
                ("\u{2190}\u{2192}", "Case"),
                ("c", "Curl"),
                ("/", "Search"),
                ("?", "Keys"),
            ]
        };
        parts::hints(&ui.painter().with_clip_rect(hints), t, hints.left_center(), list);
    }
}

fn note(ui: &Ui, t: &Theme, rect: Rect, title: &str, text: &str) {
    let p = ui.painter();
    let c = rect.center() - vec2(0.0, 24.0);
    parts::text(p, c, Align2::CENTER_CENTER, title, W::Bold, 16.0, t.text);
    let w = (rect.width() - 48.0).min(460.0);
    crate::theme::layout::centered(p, c + vec2(0.0, 28.0), text, W::Medium, 13.0, t.subtle, w);
}

/// What the person gives to their agent for the first time.
pub const PROMPT: &str = "Describe this project's API in Roundtrip. Run `roundtrip --guide` and follow it: every endpoint \
with its inputs, cases and answers, and flows for the main things people do with the API.";

/// The first start: nothing is described yet.
fn welcome(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().clone();
    let w = (rect.width() - 48.0).min(520.0);
    let left = rect.center().x - w / 2.0;
    let mut y = (rect.center().y - 236.0).max(rect.min.y + 24.0);
    parts::brand(&p, t, Rect::from_min_size(pos2(left, y), vec2(52.0, 52.0)));
    y += 76.0;
    let title = parts::wrapped(&p, "See your API, and try it", W::Bold, 24.0, t.text, w, 2);
    p.galley(pos2(left, y), title.clone(), t.text);
    y += title.size().y + 10.0;
    let words = "Your agent reads the code and writes down every endpoint. You send calls, try odd inputs and watch \
                 whole flows run. When the code changes, the agent updates the page.";
    let g = parts::wrapped(&p, words, W::Medium, 14.0, t.subtle, w, 8);
    p.galley(pos2(left, y), g.clone(), t.subtle);
    y += g.size().y + 26.0;
    let line = "Paste this into Claude Code, or another agent, in the project folder:";
    let r = parts::cut(&p, pos2(left, y + 8.0), line, W::SemiBold, 13.0, t.text, w);
    y = r.max.y + 10.0;
    let h = prompt(ui, t, app, Rect::from_min_size(pos2(left, y), vec2(w, 0.0)), PROMPT, "welcome");
    y += h + 26.0;
    let row = Rect::from_min_size(pos2(left, y), vec2(w, 30.0));
    at(ui, row, "welcome-row", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if parts::button(ui, t, "Look at an example", Btn::Secondary, Some(Icon::Play), None).clicked() {
                app.open_demo();
            }
            if parts::button(ui, t, "Import OpenAPI", Btn::Secondary, Some(Icon::Down), None).clicked() {
                app.modal = Some(Modal::Import { from: String::new() });
            }
        });
    });
    let gear = Rect::from_min_size(pos2(rect.max.x - 44.0, rect.min.y + 12.0), vec2(32.0, 32.0));
    settings_button(ui, t, app, gear);
}

pub fn settings_button(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let resp = at(ui, r, "gear", |ui| parts::icon_button(ui, t, Icon::Gear, r.width())).on_hover_text("Settings");
    app.theme_button = resp.rect;
    if resp.clicked() {
        app.theme_menu = !app.theme_menu;
    }
}

/// A text for the agent with a Copy button. Takes the place and the width of `r`, and returns its height.
pub fn prompt(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect, text: &str, id: &str) -> f32 {
    let p = ui.painter().clone();
    let g = parts::wrapped(&p, text, W::Mono, 12.0, t.text, r.width() - 32.0, 20);
    let h = g.size().y + 66.0;
    let r = Rect::from_min_size(r.min, vec2(r.width(), h));
    p.rect_filled(r, CornerRadius::same(10), t.hl_low.lerp_to_gamma(t.hl_med, 0.25));
    p.galley(r.min + vec2(16.0, 14.0), g, t.text);
    let b = Rect::from_min_size(pos2(r.min.x + 16.0, r.max.y - 40.0), vec2(r.width() - 32.0, 28.0));
    if at(ui, b, id, |ui| parts::button(ui, t, "Copy", Btn::Primary, Some(Icon::Copy), None)).clicked() {
        app.copy(text, "the prompt");
    }
    h
}

/// A piece of text that wraps. Takes the width that is left.
pub fn para(ui: &mut Ui, text: &str, w: W, size: f32, c: Color32, rows: usize) {
    let g = parts::wrapped(ui.painter(), text, w, size, c, ui.available_width(), rows);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, c);
}

/// A small heading over a part of a page. `note` goes to its right.
pub fn heading(ui: &mut Ui, t: &Theme, text: &str, note: &str) {
    ui.add_space(22.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    let x = parts::text(p, r.left_center(), Align2::LEFT_CENTER, text, W::SemiBold, 13.0, t.text).max.x + 9.0;
    parts::cut(p, pos2(x, r.center().y + 0.5), note, W::Medium, 12.0, t.muted, r.max.x - x);
    ui.add_space(8.0);
}

/// A word that does something, with no fill.
pub fn link(ui: &mut Ui, t: &Theme, text: &str, size: f32, w: W) -> Response {
    let ts = parts::text_size(ui.painter(), text, w, size);
    let width = ts.x.min(ui.available_width());
    let (r, resp) = ui.allocate_exact_size(vec2(width, ts.y + 4.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let c = t.subtle.lerp_to_gamma(t.text, k);
    parts::cut(ui.painter(), r.left_center(), text, w, size, c, width + 1.0);
    resp
}

pub fn method_color(t: &Theme, method: &str, bg: Color32) -> Color32 {
    let c = match method {
        "GET" | "HEAD" | "OPTIONS" => t.foam,
        "POST" => t.iris,
        "DELETE" => t.love,
        _ => t.gold,
    };
    t.readable(c, bg)
}

pub fn status_color(t: &Theme, status: u16, bg: Color32) -> Color32 {
    let c = match status {
        0..400 => t.foam,
        400..500 => t.gold,
        _ => t.love,
    };
    t.readable(c, bg)
}

/// A line of a menu. Closes the menu on click.
pub fn entry(ui: &mut Ui, label: &str) -> bool {
    let hit = ui.button(label).clicked();
    if hit {
        ui.close();
    }
    hit
}

/// Runs `f` in a child Ui at `rect`. The parent's cursor stays where it was.
pub fn at<R>(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(salt));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    f(&mut child)
}

/// A row that lights up under the pointer. `on` is the selected one. Returns the color of the fill.
pub fn row_fill(ui: &Ui, t: &Theme, r: Rect, resp: &Response, on: bool) -> Color32 {
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if on { Theme::tint(t.iris, 0.16) } else { t.hl_med.gamma_multiply(0.55 * hover) };
    ui.painter().rect_filled(r, CornerRadius::same(7), fill);
    fill
}

/// The tone behind a text field. Focus makes it brighter, no outline.
pub fn field_fill(ui: &Ui, t: &Theme, id: Id) -> Color32 {
    let k = motion::toggle(ui.ctx(), id.with("focus"), ui.memory(|m| m.has_focus(id)));
    t.hl_low.lerp_to_gamma(t.hl_med, 0.45 + 0.55 * k)
}

#[derive(Default)]
pub struct Field<'a> {
    pub hint: &'a str,
    pub icon: Option<Icon>,
    pub mono: bool,
    pub secret: bool,
    /// Room for a button at the right end.
    pub right: f32,
}

/// A one-line text field.
pub fn field(ui: &mut Ui, t: &Theme, rect: Rect, id: Id, text: &mut String, f: Field) -> Response {
    let p = ui.painter().clone();
    let fill = field_fill(ui, t, id);
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let mut left = 12.0;
    if let Some(ic) = f.icon {
        let c = if ui.memory(|m| m.has_focus(id)) { t.iris } else { t.muted };
        parts::icon(&p, pos2(rect.min.x + 17.0, rect.center().y), ic, 14.0, c);
        left = 32.0;
    }
    let inner = Rect::from_min_max(
        pos2(rect.min.x + left, rect.min.y + 1.0),
        pos2(rect.max.x - 12.0 - f.right, rect.max.y - 1.0),
    );
    let fo = if f.mono { font(W::Mono, 12.5) } else { font(W::Medium, 13.0) };
    // A hint is an example. It must not look like a value.
    let hint = t.muted.lerp_to_gamma(fill, 0.25);
    let edit = TextEdit::singleline(text)
        .id(id)
        .password(f.secret)
        .frame(eframe::egui::Frame::NONE)
        .margin(Margin::ZERO)
        .hint_text(RichText::new(f.hint).font(fo.clone()).color(hint))
        .font(fo)
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    at(ui, inner, id, |ui| ui.put(inner, edit))
}
