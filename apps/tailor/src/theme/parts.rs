//! Small painted parts the views share. They match Lookout and Lineup. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Palette,
    Gear,
    Refresh,
    Plus,
    Minus,
    Up,
    Down,
    Chevron,
    Search,
    Font,
    Cursor,
    Keyboard,
    Bolt,
    Prompt,
    Mouse,
    Sun,
    Grid,
    Info,
    Laptop,
    Monitor,
    Globe,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), CornerRadius::same((r * k) as u8), st, StrokeKind::Middle);
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                p.line_segment([pt(8.0 + co * 4.4, 8.0 + s * 4.4), pt(8.0 + co * 6.2, 8.0 + s * 6.2)], st);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Palette => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            for (x, y) in [(5.6, 6.6), (8.0, 5.0), (10.4, 6.6)] {
                p.circle_filled(pt(x, y), 1.0 * k, c);
            }
            p.circle_stroke(pt(9.6, 10.4), 1.2 * k, st);
        }
        Icon::Refresh => {
            arc(p, pt(8.0, 8.0), 5.0 * k, -60.0, 230.0, st);
            line(&[(12.6, 1.9), (12.5, 4.0), (10.4, 4.1)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Minus => line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Up => line(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]),
        Icon::Down | Icon::Chevron => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.2 * k, st);
            line(&[(10.2, 10.2), (13.5, 13.5)]);
        }
        Icon::Font => {
            line(&[(2.0, 13.0), (6.0, 3.0), (10.0, 13.0)]);
            line(&[(3.6, 9.5), (8.4, 9.5)]);
            p.circle_stroke(pt(12.0, 10.8), 2.2 * k, st);
            line(&[(14.2, 8.4), (14.2, 13.0)]);
        }
        Icon::Cursor => {
            p.add(Shape::closed_line(
                [(4.0, 2.0), (4.0, 13.0), (7.0, 10.2), (9.2, 14.5), (11.0, 13.6), (8.9, 9.4), (12.8, 9.4)]
                    .iter()
                    .map(|&(x, y)| pt(x, y))
                    .collect(),
                st,
            ));
        }
        Icon::Keyboard => {
            boxed(1.5, 4.0, 14.5, 12.5, 2.0);
            for x in [4.5, 7.0, 9.5, 12.0] {
                p.circle_filled(pt(x, 6.8), 0.8 * k, c);
            }
            line(&[(5.0, 9.8), (11.0, 9.8)]);
        }
        Icon::Bolt => {
            p.add(Shape::closed_line(
                [(9.2, 1.8), (3.6, 9.0), (7.6, 9.0), (6.8, 14.2), (12.4, 6.8), (8.4, 6.8)].iter().map(|&(x, y)| pt(x, y)).collect(),
                st,
            ));
        }
        Icon::Prompt => {
            line(&[(3.5, 4.5), (7.0, 8.0), (3.5, 11.5)]);
            line(&[(8.5, 12.0), (13.0, 12.0)]);
        }
        Icon::Mouse => {
            boxed(4.0, 1.5, 12.0, 14.5, 4.0);
            line(&[(8.0, 3.8), (8.0, 6.2)]);
        }
        Icon::Sun => {
            p.circle_stroke(pt(8.0, 8.0), 3.0 * k, st);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (s, cs) = a.sin_cos();
                line(&[(8.0 + cs * 5.0, 8.0 + s * 5.0), (8.0 + cs * 6.8, 8.0 + s * 6.8)]);
            }
        }
        Icon::Grid => {
            for (x, y) in [(2.5, 2.5), (9.0, 2.5), (2.5, 9.0), (9.0, 9.0)] {
                boxed(x, y, x + 4.5, y + 4.5, 1.0);
            }
        }
        Icon::Info => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            line(&[(8.0, 7.2), (8.0, 11.2)]);
            p.circle_filled(pt(8.0, 4.9), 0.9 * k, c);
        }
        Icon::Laptop => {
            boxed(3.5, 3.5, 12.5, 10.5, 1.0);
            line(&[(1.5, 12.5), (14.5, 12.5)]);
        }
        Icon::Monitor => {
            boxed(2.0, 3.0, 14.0, 11.0, 1.5);
            line(&[(8.0, 11.0), (8.0, 13.5)]);
            line(&[(5.0, 13.5), (11.0, 13.5)]);
        }
        Icon::Globe => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            p.add(Shape::ellipse_stroke(pt(8.0, 8.0), vec2(2.6, 6.0) * k, st));
            line(&[(2.0, 8.0), (14.0, 8.0)]);
        }
    }
}

/// An arc from `from` to `to` degrees. 0 points right, 90 points down, as on screen.
fn arc(p: &Painter, center: Pos2, r: f32, from: f32, to: f32, st: Stroke) {
    let n = (((to - from).abs() / 12.0).ceil() as usize).max(2);
    let pts = (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            center + vec2(a.cos() * r, a.sin() * r)
        })
        .collect();
    p.add(Shape::line(pts, st));
}

/// A turning arc. The caller asks for repaints while it shows.
pub fn spinner(p: &Painter, center: Pos2, r: f32, c: Color32, time: f64) {
    let start = (time * 360.0) as f32 % 360.0;
    arc(p, center, r, start, start + 270.0, Stroke::new(1.6, c));
}

/// An on/off switch, 34 by 20.
pub fn switch(ui: &mut Ui, t: &Theme, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), t.hl_med.lerp_to_gamma(t.iris, k));
    let knob = if on { t.on_accent(t.iris) } else { t.text };
    p.circle_filled(pos2(rect.min.x + 10.0 + k * 14.0, rect.center().y), 7.0, knob);
    resp
}

/// The app mark, like assets/icon.svg: three slider tracks with knobs, on a gold tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.gold);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    for (y, knob) in [(156.0, 316.0), (256.0, 196.0), (356.0, 276.0)] {
        p.line_segment([at(104.0, y), at(408.0, y)], Stroke::new((28.0 * k).max(1.5), ink));
        p.circle_filled(at(knob, y), 46.0 * k, ink);
        p.circle_filled(at(knob, y), 18.0 * k, t.gold);
    }
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, left_center: Pos2, s: &str, c: Color32, mono: bool) -> Rect {
    let w = if mono { W::MonoMedium } else { W::SemiBold };
    let ts = text_size(p, s, w, 11.0);
    let r = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(p, r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, s, w, 11.0, t.readable(c, t.overlay));
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
}

/// Button with an optional icon before the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0 + iw + ts.x, ts.y + 14.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), Stroke::NONE, t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), Stroke::new(1.0, t.hl_med), t.text),
    };
    p.rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    let mut x = rect.min.x + 12.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    text(&p, pos2(x, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, on: bool) -> Response {
    small_icon_button(ui, t, ic, on, 29.0)
}

pub fn small_icon_button(ui: &mut Ui, t: &Theme, ic: Icon, on: bool, side: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.16) } else { t.surface.lerp_to_gamma(t.overlay, hover) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on { t.iris } else { t.subtle.lerp_to_gamma(t.text, hover) };
    icon(p, rect.center(), ic, side * 0.52, c);
    resp
}

/// A choice chip. `on` marks the chosen one.
pub fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool) -> Response {
    let p = ui.painter().clone();
    let face = if label.starts_with(|c: char| c.is_ascii_digit()) { W::MonoMedium } else { W::SemiBold };
    let ts = text_size(&p, label, face, 12.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ts.x + 22.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = if on {
        (Theme::tint(t.iris, 0.18), Stroke::new(1.0, t.iris), t.readable(t.iris, t.surface))
    } else {
        (t.overlay.lerp_to_gamma(t.hl_med, hover * 0.6), Stroke::new(1.0, t.hl_med), t.text)
    };
    p.rect(rect, CornerRadius::same(7), fill, stroke, StrokeKind::Inside);
    text(&p, rect.center(), Align2::CENTER_CENTER, label, face, 12.0, tc);
    resp
}

/// What a slider did this frame.
pub struct Slid {
    pub value: f32,
    /// True while the value moves.
    pub changed: bool,
    /// True once, when the drag or click ends. Save on this.
    pub released: bool,
}

/// A horizontal slider over a span, snapped to its step. `track` paints a custom track, or None for the plain one.
/// A slider's lowest and highest value and its step.
#[derive(Clone, Copy)]
pub struct Span(pub f32, pub f32, pub f32);

/// Paints a custom track in the bar rect.
pub type Track<'a> = Option<&'a dyn Fn(&Painter, Rect)>;

pub fn slider(ui: &mut Ui, t: &Theme, id: Id, width: f32, value: f32, span: Span, track: Track) -> Slid {
    let (range, step) = ((span.0, span.1), span.2);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let bar = Rect::from_min_max(pos2(rect.min.x + 9.0, rect.center().y - 3.0), pos2(rect.max.x - 9.0, rect.center().y + 3.0));
    let span = range.1 - range.0;
    let mut v = value;
    let mut changed = false;
    if (resp.dragged() || resp.clicked() || resp.drag_started())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let f = ((pos.x - bar.min.x) / bar.width()).clamp(0.0, 1.0);
        let raw = range.0 + f * span;
        let snapped = ((raw - range.0) / step).round() * step + range.0;
        let snapped = snapped.clamp(range.0, range.1);
        if (snapped - value).abs() > f32::EPSILON {
            v = snapped;
            changed = true;
        }
    }
    let frac = ((v - range.0) / span).clamp(0.0, 1.0);
    let p = ui.painter();
    match track {
        Some(paint) => paint(p, bar),
        None => {
            p.rect_filled(bar, CornerRadius::same(3), t.hl_med);
            let fill = Rect::from_min_max(bar.min, pos2(bar.min.x + bar.width() * frac, bar.max.y));
            p.rect_filled(fill, CornerRadius::same(3), t.iris);
        }
    }
    let hover = motion::toggle(ui.ctx(), id.with("hover"), resp.hovered() || resp.dragged());
    let knob = pos2(bar.min.x + bar.width() * frac, bar.center().y);
    p.circle_filled(knob, 8.0 + hover, t.text);
    p.circle_stroke(knob, 8.0 + hover, Stroke::new(1.0, t.hl_high));
    Slid { value: v, changed, released: resp.drag_stopped() || resp.clicked() }
}

/// A "-  value  +" stepper. Returns -1, 0 or 1.
pub fn stepper(ui: &mut Ui, t: &Theme, value: &str, width: f32) -> i32 {
    let mut out = 0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if small_icon_button(ui, t, Icon::Minus, false, 28.0).clicked() {
            out = -1;
        }
        let (r, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let p = ui.painter();
        p.rect(r, CornerRadius::same(7), t.overlay, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
        text(p, r.center(), Align2::CENTER_CENTER, value, W::MonoMedium, 12.5, t.text);
        if small_icon_button(ui, t, Icon::Plus, false, 28.0).clicked() {
            out = 1;
        }
    });
    out
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus and toasts use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(10).shadow(t.shadow_sm())
}
