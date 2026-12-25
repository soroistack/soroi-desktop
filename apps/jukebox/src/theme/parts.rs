//! Small painted parts the views share. They match the other Soroi Desktop apps. No icon font.

use std::f32::consts::PI;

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

/// Text cut with an ellipsis to fit `max` width.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if text_size(p, &cut, w, size).x <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "\u{2026}"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Check,
    X,
    Back,
    Play,
    Pause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    Muted,
    Save,
    Saved,
    AddQueue,
    Search,
    Gear,
    List,
    Note,
    Open,
    Copy,
    Computer,
    Phone,
    Speaker,
    Tv,
    /// Bars of different heights: the mixes with their scores.
    Bars,
    /// Two circles that share a part: songs that go together.
    Alike,
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 18;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5 * k.max(1.0), c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| pt(x, y)).collect(), c, Stroke::NONE));
    };
    let block = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_filled(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), CornerRadius::same(1), c);
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(
            Rect::from_min_max(pt(x0, y0), pt(x1, y1)),
            CornerRadius::same((r * k) as u8),
            st,
            StrokeKind::Middle,
        );
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Back => {
            line(&[(13.0, 8.0), (3.5, 8.0)]);
            line(&[(7.5, 4.0), (3.5, 8.0), (7.5, 12.0)]);
        }
        Icon::Play => fill(&[(4.5, 2.6), (13.4, 8.0), (4.5, 13.4)]),
        Icon::Pause => {
            block(4.0, 2.8, 6.8, 13.2);
            block(9.2, 2.8, 12.0, 13.2);
        }
        Icon::Next => {
            fill(&[(3.0, 3.0), (10.5, 8.0), (3.0, 13.0)]);
            block(11.2, 3.0, 13.0, 13.0);
        }
        Icon::Prev => {
            fill(&[(13.0, 3.0), (13.0, 13.0), (5.5, 8.0)]);
            block(3.0, 3.0, 4.8, 13.0);
        }
        Icon::Shuffle => {
            line(&[(1.8, 4.5), (4.6, 4.5), (10.4, 11.5), (14.0, 11.5)]);
            line(&[(1.8, 11.5), (4.6, 11.5), (6.3, 9.4)]);
            line(&[(8.7, 6.6), (10.4, 4.5), (14.0, 4.5)]);
            line(&[(12.0, 2.4), (14.2, 4.5), (12.0, 6.6)]);
            line(&[(12.0, 9.4), (14.2, 11.5), (12.0, 13.6)]);
        }
        Icon::Repeat | Icon::RepeatOne => {
            line(&[(2.2, 8.0), (2.2, 6.0), (3.7, 4.5), (13.0, 4.5)]);
            line(&[(10.9, 2.4), (13.1, 4.5), (10.9, 6.6)]);
            line(&[(13.8, 8.0), (13.8, 10.0), (12.3, 11.5), (3.0, 11.5)]);
            line(&[(5.1, 9.4), (2.9, 11.5), (5.1, 13.6)]);
            if ic == Icon::RepeatOne {
                line(&[(7.3, 7.1), (8.4, 6.6), (8.4, 9.7)]);
            }
        }
        Icon::Volume | Icon::Muted => {
            fill(&[(1.5, 6.0), (4.2, 6.0), (4.2, 10.0), (1.5, 10.0)]);
            fill(&[(4.0, 6.0), (8.0, 2.8), (8.0, 13.2), (4.0, 10.0)]);
            if ic == Icon::Muted {
                line(&[(10.4, 6.0), (14.4, 10.0)]);
                line(&[(14.4, 6.0), (10.4, 10.0)]);
            } else {
                p.add(Shape::line(arc(pt(8.2, 8.0), 2.7 * k, -PI * 0.3, PI * 0.3), st));
                p.add(Shape::line(arc(pt(8.2, 8.0), 5.5 * k, -PI * 0.3, PI * 0.3), st));
            }
        }
        Icon::Save => {
            p.circle_stroke(pt(8.0, 8.0), 6.2 * k, st);
            line(&[(8.0, 5.2), (8.0, 10.8)]);
            line(&[(5.2, 8.0), (10.8, 8.0)]);
        }
        Icon::Saved => {
            p.circle_stroke(pt(8.0, 8.0), 6.2 * k, st);
            line(&[(5.2, 8.2), (7.2, 10.2), (10.9, 6.0)]);
        }
        Icon::Bars => {
            line(&[(3.0, 13.0), (3.0, 7.0)]);
            line(&[(8.0, 13.0), (8.0, 3.0)]);
            line(&[(13.0, 13.0), (13.0, 9.5)]);
        }
        Icon::Alike => {
            p.circle_stroke(pt(5.9, 8.0), 4.1 * k, st);
            p.circle_stroke(pt(10.1, 8.0), 4.1 * k, st);
        }
        Icon::AddQueue => {
            line(&[(2.0, 4.0), (14.0, 4.0)]);
            line(&[(2.0, 8.0), (8.5, 8.0)]);
            line(&[(2.0, 12.0), (8.5, 12.0)]);
            line(&[(12.0, 7.6), (12.0, 12.8)]);
            line(&[(9.4, 10.2), (14.6, 10.2)]);
        }
        Icon::Home => {
            line(&[(2.5, 7.6), (8.0, 2.8), (13.5, 7.6)]);
            line(&[(4.0, 6.6), (4.0, 13.2), (12.0, 13.2), (12.0, 6.6)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.25 * k, st);
            line(&[(10.2, 10.2), (13.5, 13.5)]);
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
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                p.circle_filled(pt(3.0, y), 1.0 * k, c);
                line(&[(6.0, y), (13.5, y)]);
            }
        }
        Icon::Note => {
            line(&[(6.0, 12.0), (6.0, 3.2), (13.0, 2.0), (13.0, 10.6)]);
            p.circle_filled(pt(4.3, 12.2), 1.9 * k, c);
            p.circle_filled(pt(11.3, 10.8), 1.9 * k, c);
        }
        Icon::Open => {
            line(&[(7.0, 3.5), (3.0, 3.5), (3.0, 13.0), (12.5, 13.0), (12.5, 9.0)]);
            line(&[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5)]);
            line(&[(13.3, 2.7), (7.5, 8.5)]);
        }
        Icon::Copy => {
            frame(5.5, 5.5, 13.5, 13.5, 2.0);
            line(&[(3.0, 10.5), (2.5, 10.5), (2.5, 2.5), (10.5, 2.5), (10.5, 3.0)]);
        }
        Icon::Computer => {
            frame(3.0, 3.0, 13.0, 10.5, 1.5);
            line(&[(1.2, 13.0), (14.8, 13.0)]);
        }
        Icon::Phone => {
            frame(4.5, 1.8, 11.5, 14.2, 2.0);
            line(&[(7.2, 11.8), (8.8, 11.8)]);
        }
        Icon::Speaker => {
            frame(3.8, 1.8, 12.2, 14.2, 2.0);
            p.circle_stroke(pt(8.0, 9.8), 2.2 * k, st);
            p.circle_filled(pt(8.0, 4.8), 0.95 * k, c);
        }
        Icon::Tv => {
            frame(1.8, 3.0, 14.2, 11.2, 1.5);
            line(&[(5.5, 13.8), (10.5, 13.8)]);
        }
    }
}

/// The app mark, like assets/icon.svg: a jukebox with a record in its window.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.gold);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let (top, foot) = ((148.0 * k) as u8, (24.0 * k) as u8);
    let body = CornerRadius { nw: top, ne: top, sw: foot, se: foot };
    p.rect_filled(Rect::from_min_max(at(108.0, 90.0), at(404.0, 420.0)), body, ink);
    for (r, c) in [(96.0, t.gold), (68.0, ink), (22.0, t.gold)] {
        p.circle_filled(at(256.0, 232.0), r * k, c);
    }
    for x in [156.0, 228.0, 300.0] {
        p.rect_filled(Rect::from_min_max(at(x, 354.0), at(x + 56.0, 382.0)), CornerRadius::ZERO, t.gold);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
}

/// Button with an optional icon before and a kbd hint after the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>, hint: Option<&str>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let hs = hint.map(|h| text_size(&p, h, W::MonoMedium, 10.0));
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let w = 24.0 + iw + ts.x + hs.map_or(0.0, |h| 6.0 + h.x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ts.y + 13.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text),
    };
    p.rect_filled(rect, CornerRadius::same(7), fill);
    focus_ring(&p, t, rect, 7, &resp);
    let mut x = rect.min.x + 12.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    let left = pos2(x, rect.center().y);
    text(&p, left, Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    if let Some(h) = hint {
        let at = left + vec2(ts.x + 6.0, 0.0);
        text(&p, at, Align2::LEFT_CENTER, h, W::MonoMedium, 10.0, tc.gamma_multiply(0.7));
    }
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, color: Option<Color32>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_med.gamma_multiply(hover));
    }
    focus_ring(p, t, rect, 8, &resp);
    let c = color.unwrap_or(t.subtle.lerp_to_gamma(t.text, hover));
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// Floating panel frame: overlay fill and a soft shadow, no border.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(12).shadow(t.shadow())
}

/// Shows which control has the keyboard focus after Tab.
pub fn focus_ring(p: &Painter, t: &Theme, rect: Rect, radius: u8, resp: &Response) {
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.5, t.iris), StrokeKind::Inside);
    }
}

/// The round play or pause button.
pub fn play_button(ui: &mut Ui, t: &Theme, playing: bool, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.circle_filled(rect.center(), size / 2.0, t.iris.lerp_to_gamma(t.text, 0.14 * hover));
    if resp.has_focus() {
        p.circle_stroke(rect.center(), size / 2.0 + 3.0, Stroke::new(1.5, t.iris));
    }
    let ic = if playing { Icon::Pause } else { Icon::Play };
    icon(p, rect.center(), ic, size * 0.42, t.on_accent(t.iris));
    resp
}

/// A slider from 0 to 1. The first value is what it shows, the second is set once, on a click or when a drag ends.
/// Spotify gets one request for a drag, not one for each pixel.
pub fn slider(ui: &mut Ui, t: &Theme, rect: Rect, id: Id, value: f32, on: bool) -> (f32, Option<f32>) {
    let sense = if on { Sense::click_and_drag() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    let mut shown = value.clamp(0.0, 1.0);
    let mut set = None;
    if on {
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if let Some(pos) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.drag_stopped() || resp.clicked())
        {
            shown = ((pos.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
            if resp.drag_stopped() || resp.clicked() {
                set = Some(shown);
            }
        }
    }
    let live = motion::toggle(ui.ctx(), id.with("live"), on && (resp.hovered() || resp.dragged()));
    let p = ui.painter();
    let h = 4.0 + 2.0 * live;
    let line = Rect::from_center_size(rect.center(), vec2(rect.width(), h));
    let r = CornerRadius::same((h / 2.0) as u8);
    p.rect_filled(line, r, t.hl_med);
    let x = line.min.x + line.width() * shown;
    let c = if on { t.iris } else { t.muted };
    if shown > 0.0 {
        p.rect_filled(Rect::from_min_max(line.min, pos2(x, line.max.y)), r, c);
    }
    if live > 0.0 {
        p.circle_filled(pos2(x, line.center().y), 6.5 * live, t.text);
    }
    if resp.has_focus() {
        p.circle_stroke(pos2(x, line.center().y), 9.0, Stroke::new(1.5, t.iris));
    }
    (shown, set)
}
