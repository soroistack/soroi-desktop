//! Painted controls in the Soroi Desktop style, like Upkeep: tone fills, no borders, a brighter fill on hover and focus.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    TextEdit, Ui, pos2, vec2,
};

use crate::theme::{Theme, W, font, motion};

pub const BUTTON_H: f32 = 34.0;
pub const FIELD_H: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Gear,
    Check,
    Plus,
    Trash,
    Play,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    match ic {
        Icon::Gear => {
            p.circle_stroke(center, 2.2 * k, st);
            p.circle_stroke(center, 4.6 * k, st);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (s, co) = a.sin_cos();
                p.line_segment([center + vec2(co, s) * 4.6 * k, center + vec2(co, s) * 6.8 * k], Stroke::new(2.0, c));
            }
        }
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.5, 2.5), (9.5, 2.5), (10.0, 4.0)]);
            line(&[(4.0, 4.0), (5.0, 13.5), (11.0, 13.5), (12.0, 4.0)]);
            line(&[(6.8, 6.5), (6.8, 11.0)]);
            line(&[(9.2, 6.5), (9.2, 11.0)]);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(5.0, 3.0), pt(13.0, 8.0), pt(5.0, 13.0)], c, Stroke::NONE));
        }
    }
}

fn colors(t: &Theme, kind: Btn, hover: f32) -> (Color32, Color32) {
    match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text),
        Btn::Ghost => (t.overlay.gamma_multiply(hover), t.subtle.lerp_to_gamma(t.text, hover)),
    }
}

/// A button with an optional icon before the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), font(W::SemiBold, 13.0), Color32::PLACEHOLDER);
    let iw = if ic.is_some() { 22.0 } else { 0.0 };
    let w = (32.0 + iw + galley.size().x).max(72.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, BUTTON_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, tc) = colors(t, kind, hover);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let content = iw + galley.size().x;
    let mut x = rect.center().x - content / 2.0;
    if let Some(ic) = ic {
        icon(p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    p.galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y / 2.0), galley, tc);
    resp
}

/// A square button with only an icon. `hint` shows on hover.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, hint: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, c) = colors(t, Btn::Ghost, hover);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), fill);
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// A one-line text field, 40 px tall, filled a tone darker than the card. Focus makes the fill brighter.
pub fn field(ui: &mut Ui, t: &Theme, id: Id, text: &mut String, hint: &str, width: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, FIELD_H), Sense::hover());
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let k = motion::toggle(ui.ctx(), id.with("focus"), focused);
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.base.lerp_to_gamma(t.overlay, k));
    let inner = rect.shrink2(vec2(12.0, 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 14.0)).color(t.muted))
        .font(font(W::Medium, 14.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}

/// A row with a label, a note under it and a switch at the right. Flips `on` on click and returns true.
pub fn switch_row(ui: &mut Ui, t: &Theme, on: &mut bool, label: &str, note: &str) -> bool {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), *on);
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7 * hover));
    }
    let x = rect.min.x + 10.0;
    p.text(pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, label, font(W::SemiBold, 13.0), t.text);
    p.text(pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, note, font(W::Medium, 11.0), t.muted);
    let sw = Rect::from_center_size(pos2(rect.max.x - 25.0, rect.center().y), vec2(30.0, 18.0));
    p.rect_filled(sw, CornerRadius::same(9), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if k > 0.5 { t.on_accent(t.iris) } else { t.surface };
    p.circle_filled(pos2(sw.min.x + 9.0 + k * 12.0, sw.center().y), 6.0, knob);
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A row of choices on a darker tone. The chosen one gets an iris tint. Returns the index clicked.
pub fn segmented(ui: &mut Ui, t: &Theme, id: &str, options: &[String], active: Option<usize>) -> Option<usize> {
    let p = ui.painter().clone();
    let size = |s: &str| p.layout_no_wrap(s.to_string(), font(W::SemiBold, 13.0), Color32::PLACEHOLDER).size();
    let widths: Vec<f32> = options.iter().map(|o| size(o).x + 24.0).collect();
    let item_h = 28.0;
    let total = vec2(widths.iter().sum::<f32>() + 2.0 * (options.len() as f32 - 1.0) + 6.0, item_h + 6.0);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    p.rect_filled(rect, CornerRadius::same(8), t.base);
    let mut x = rect.min.x + 3.0;
    let mut clicked = None;
    for (i, (o, w)) in options.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, item_h));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = Some(i) == active;
        let c = if on {
            p.rect_filled(r, CornerRadius::same(6), Theme::tint(t.iris, 0.18));
            t.readable(t.iris, t.base)
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(6), t.overlay);
            t.text
        } else {
            t.subtle
        };
        p.text(r.center(), Align2::CENTER_CENTER, o, font(W::SemiBold, 13.0), c);
        if resp.clicked() && !on {
            clicked = Some(i);
        }
        x += w + 2.0;
    }
    clicked
}

/// A theme choice: three dots in the theme's own colors and its name. Returns the click.
pub fn swatch(ui: &mut Ui, t: &Theme, label: &str, colors: [Color32; 3], on: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), font(W::SemiBold, 13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 58.0, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.18) } else { t.base.lerp_to_gamma(t.overlay, hover) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    for (i, c) in colors.iter().enumerate() {
        p.circle_filled(pos2(rect.min.x + 14.0 + i as f32 * 9.0, rect.center().y), 5.0, *c);
    }
    let tc = if on { t.readable(t.iris, t.surface) } else { t.text };
    p.galley_with_override_text_color(pos2(rect.min.x + 46.0, rect.center().y - galley.size().y / 2.0), galley, tc);
    resp
}

/// A small label above a group of controls.
pub fn heading(text: &str, t: &Theme) -> RichText {
    RichText::new(text).font(font(W::SemiBold, 12.0)).color(t.subtle)
}

/// A status dot and a line of text: green while the backup runs, gold while it does not.
pub fn state_line(ui: &mut Ui, t: &Theme, ok: bool, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, if ok { t.foam } else { t.gold });
        ui.label(RichText::new(text).font(font(W::Medium, 13.0)));
    });
}
