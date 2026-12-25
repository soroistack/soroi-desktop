mod detail;
mod downloads;
mod keys;
mod search;
mod settings;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Margin, Rect, Response, Sense, TextEdit, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::{App, Page};
use crate::fmt;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, motion};

const RAIL_W: f32 = 212.0;
/// Below this window width the rail shows icons only.
const COMPACT: f32 = 720.0;

pub fn compact(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() < COMPACT
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let compact = compact(ui);
    let rail = Rect::from_min_size(rect.min, vec2(if compact { 56.0 } else { RAIL_W }, rect.height()));
    let main = Rect::from_min_max(pos2(rail.max.x, rect.min.y), rect.max);
    ui.painter().rect_filled(rail, CornerRadius::ZERO, t.surface);
    let pad = if compact { 10.0 } else { 14.0 };
    ui.scope_builder(UiBuilder::new().max_rect(rail.shrink2(vec2(pad, 18.0))), |ui| rail_ui(ui, t, app, compact));
    let (left, right) = if compact { (14.0, 12.0) } else { (28.0, 24.0) };
    let inner = Rect::from_min_max(main.min + vec2(left, 20.0), main.max - vec2(right, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| match app.page {
        Page::Downloads => downloads::show(ui, t, app),
        Page::Search => search::show(ui, t, app),
        Page::Settings => settings::show(ui, t, app),
    });
    keys::overlay(ui.ctx(), t, app);
}

fn rail_ui(ui: &mut Ui, t: &Theme, app: &mut App, compact: bool) {
    let p = ui.painter().clone();
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let mark = Rect::from_min_size(
        pos2(head.min.x + if compact { 5.0 } else { 4.0 }, head.center().y - 13.0),
        vec2(26.0, 26.0),
    );
    parts::brand(&p, t, mark);
    if !compact {
        parts::text(&p, pos2(mark.max.x + 10.0, head.center().y), Align2::LEFT_CENTER, "Swarm", W::Bold, 16.0, t.text);
    }
    ui.add_space(20.0);
    let running = app.snap.torrents.iter().filter(|t| t.state.running() && !t.finished()).count();
    let items = [
        (Page::Downloads, Icon::List, "Downloads", (running > 0).then(|| running.to_string()), "Ctrl 1"),
        (Page::Search, Icon::Search, "Search", None, "Ctrl 2"),
        (Page::Settings, Icon::Gear, "Settings", None, "Ctrl 3"),
    ];
    for (page, ic, label, badge, key) in items {
        let on = app.page == page;
        let resp = if compact {
            nav(ui, t, ic, "", None, on).on_hover_text(format!("{label} ({key})"))
        } else {
            nav(ui, t, ic, label, badge.as_deref(), on).on_hover_text(key)
        };
        if resp.clicked() {
            app.page = page;
        }
        ui.add_space(2.0);
    }
    let bottom = ui.max_rect().max.y;
    let x = ui.max_rect().min.x + 8.0;
    let lift = if compact { 0.0 } else { 60.0 };
    let kr = Rect::from_min_max(pos2(x - 8.0, bottom - lift - 32.0), pos2(ui.max_rect().max.x, bottom - lift));
    let kresp = ui.interact(kr, ui.scope_id().with("keys"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let kc = if kresp.hovered() { t.text } else { t.muted };
    if compact {
        parts::text(&p, kr.center(), Align2::CENTER_CENTER, "?", W::MonoMedium, 13.0, kc);
    } else {
        parts::text(&p, pos2(x, kr.center().y), Align2::LEFT_CENTER, "Shortcuts", W::Medium, 12.0, kc);
        parts::text(&p, pos2(kr.max.x - 8.0, kr.center().y), Align2::RIGHT_CENTER, "?", W::MonoMedium, 11.5, t.muted);
    }
    if kresp.on_hover_text("Shortcuts").clicked() {
        app.show_keys = true;
    }
    if compact {
        return;
    }
    let s = &app.snap;
    if let Some(e) = &s.error {
        let r = Rect::from_min_max(pos2(x, bottom - 152.0), pos2(ui.max_rect().max.x, bottom - 96.0));
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.label(
                eframe::egui::RichText::new(format!("Torrents are off: {e}")).font(font(W::Medium, 11.0)).color(t.love),
            );
        });
    }
    for (i, (ic, v, c)) in [(Icon::Down, s.down, t.iris), (Icon::Up, s.up, t.foam)].into_iter().enumerate() {
        let y = bottom - 34.0 + i as f32 * 22.0;
        parts::icon(&p, pos2(x + 6.0, y), ic, 13.0, c);
        parts::text(&p, pos2(x + 20.0, y), Align2::LEFT_CENTER, &fmt::speed(v), W::MonoMedium, 12.0, t.subtle);
    }
}

fn nav(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, badge: Option<&str>, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let sel = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    let fill = t.surface.lerp_to_gamma(t.hl_low, hover).lerp_to_gamma(t.overlay, sel);
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on { t.text } else { t.subtle.lerp_to_gamma(t.text, hover) };
    parts::icon(p, pos2(rect.min.x + 18.0, rect.center().y), ic, 15.0, if on { t.iris } else { c });
    parts::text(p, pos2(rect.min.x + 36.0, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, c);
    if let Some(b) = badge {
        let bs = parts::text_size(p, b, W::MonoMedium, 11.0);
        let r = Rect::from_center_size(
            pos2(rect.max.x - 10.0 - bs.x / 2.0 - 6.0, rect.center().y),
            vec2(bs.x + 12.0, 20.0),
        );
        p.rect_filled(r, CornerRadius::same(10), Theme::tint(t.iris, 0.18));
        parts::text(p, r.center(), Align2::CENTER_CENTER, b, W::MonoMedium, 11.0, t.readable(t.iris, t.overlay));
    }
    resp
}

/// Runs `f` in a child Ui at `rect`. Unlike `scope_builder`, it leaves the parent's cursor where it was.
pub fn at<R>(
    ui: &mut Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    layout: Layout,
    f: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout).id_salt(salt));
    f(&mut child)
}

/// Page name in Bold 22 with a muted line under it.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(520.0), 48.0), Sense::hover());
    parts::text(&p, r.min, Align2::LEFT_TOP, name, W::Bold, 22.0, t.text);
    parts::text(&p, pos2(r.min.x, r.min.y + 31.0), Align2::LEFT_TOP, sub, W::Medium, 12.5, t.muted);
}

/// A one-line text field on a tone fill. Focus makes the fill brighter, no outline.
#[allow(clippy::too_many_arguments)]
pub fn field(
    ui: &mut Ui,
    t: &Theme,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    ic: Option<Icon>,
    bg: Color32,
) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let k = motion::toggle(ui.ctx(), id.with("focus"), focused);
    let p = ui.painter().clone();
    let fill = bg.lerp_to_gamma(t.overlay, 0.55 + 0.45 * k);
    p.rect_filled(rect, CornerRadius::same(9), fill);
    let left = if let Some(ic) = ic {
        let c = t.muted.lerp_to_gamma(t.iris, k);
        parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), ic, 14.0, c);
        34.0
    } else {
        12.0
    };
    let inner =
        Rect::from_min_max(pos2(rect.min.x + left, rect.min.y + 1.0), pos2(rect.max.x - 12.0, rect.max.y - 1.0));
    let size = if rect.height() > 40.0 { 14.5 } else { 13.0 };
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(eframe::egui::Frame::NONE)
        .margin(Margin::ZERO)
        .hint_text(eframe::egui::RichText::new(hint).font(font(W::Medium, size)).color(t.muted))
        .font(font(W::Medium, size))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}

/// Segmented choice. Returns the picked index on click.
pub fn segmented(ui: &mut Ui, t: &Theme, labels: &[&str], on: usize, bg: Color32) -> Option<usize> {
    let p = ui.painter().clone();
    let widths: Vec<f32> = labels.iter().map(|l| parts::text_size(&p, l, W::SemiBold, 12.0).x + 24.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 32.0), Sense::hover());
    p.rect_filled(rect, CornerRadius::same(9), bg);
    let mut x = rect.min.x + 3.0;
    let mut picked = None;
    for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, rect.height() - 6.0));
        let resp = ui
            .interact(r, ui.scope_id().with(("seg", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let sel = motion::toggle(ui.ctx(), resp.id.with("on"), i == on);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        if sel > 0.0 || hover > 0.0 {
            let fill = t.hl_low.gamma_multiply(hover * (1.0 - sel)).lerp_to_gamma(t.overlay, sel);
            p.rect_filled(r, CornerRadius::same(7), fill);
        }
        let c = t.subtle.lerp_to_gamma(t.text, sel.max(hover));
        parts::text(&p, r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.0, c);
        if resp.clicked() {
            picked = Some(i);
        }
        x += w;
    }
    picked
}

/// A small heading over a group of rows.
pub fn heading(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(ui.painter(), r.left_bottom() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM, s, W::Bold, 13.0, t.subtle);
}
