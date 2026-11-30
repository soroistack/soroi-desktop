//! Draws marks on screen. `render.rs` draws the same marks into the saved file.

use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Shape as EShape, Stroke, StrokeKind, Vec2,
    pos2,
};

use super::marks::{self, Mark, Shape};
use crate::theme::{W, font};

/// Maps picture pixels to screen points.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.zoom
    }

    pub fn rect(self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }

    pub fn to_image(self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.zoom).to_pos2()
    }
}

/// Width of one line of label text, in picture pixels.
pub fn measurer(p: &Painter) -> impl Fn(&str, f32) -> f32 + '_ {
    move |s: &str, size: f32| {
        p.layout_no_wrap(s.to_string(), font(W::SemiBold, size), Color32::PLACEHOLDER)
            .size()
            .x
    }
}

pub fn mark(p: &Painter, v: &View, m: &Mark, caret: bool) {
    let w = m.width() * v.zoom;
    let st = Stroke::new(w, m.color);
    match &m.shape {
        Shape::Arrow { from, to } => {
            let end = marks::shaft_end(*from, *to, m.width());
            p.line_segment([v.to_screen(*from), v.to_screen(end)], st);
            p.circle_filled(v.to_screen(*from), w / 2.0, m.color);
            let head = marks::arrow_head(*from, *to, m.width()).map(|q| v.to_screen(q));
            p.add(EShape::convex_polygon(
                head.to_vec(),
                m.color,
                Stroke::new(w * 0.35, m.color),
            ));
        }
        Shape::Box(r) => {
            p.rect_stroke(
                v.rect(*r),
                CornerRadius::same((w * 0.6) as u8),
                st,
                StrokeKind::Middle,
            );
        }
        Shape::Ellipse(r) => {
            let r = v.rect(*r);
            p.add(EShape::ellipse_stroke(r.center(), r.size() / 2.0, st));
        }
        Shape::Pen(pts) => line(p, v, pts, st),
        Shape::Marker(pts) => line(p, v, pts, Stroke::new(w, m.color.gamma_multiply(0.42))),
        Shape::Text { at, text } => {
            let measure = measurer(p);
            let l = marks::label(*at, text, m.size, &measure);
            let rect = v.rect(l.rect);
            p.rect_filled(rect, CornerRadius::same((l.radius * v.zoom) as u8), m.color);
            let fg = marks::on_color(m.color);
            let mut end = rect.left_top();
            for (top, s) in &l.lines {
                let r = p.text(
                    v.to_screen(*top),
                    Align2::LEFT_TOP,
                    s,
                    font(W::SemiBold, l.font * v.zoom),
                    fg,
                );
                end = pos2(r.right(), v.to_screen(*top).y);
            }
            if caret {
                let h = l.font * marks::LINE * v.zoom;
                p.line_segment(
                    [end + egui_vec(1.5, 0.0), end + egui_vec(1.5, h)],
                    Stroke::new(1.5, fg),
                );
            }
        }
        Shape::Step { at, n } => {
            let c = v.to_screen(*at);
            let r = m.size.step() * v.zoom;
            p.circle_filled(c, r, m.color);
            p.circle_stroke(c, r, Stroke::new((r * 0.12).max(1.0), Color32::WHITE));
            p.text(
                c,
                Align2::CENTER_CENTER,
                n.to_string(),
                font(W::Bold, r * 1.1),
                marks::on_color(m.color),
            );
        }
        // The picture under it is already pixelated. Only a new, unfinished area needs an outline.
        Shape::Pixelate(_) => {}
    }
}

fn egui_vec(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn line(p: &Painter, v: &View, pts: &[Pos2], st: Stroke) {
    let screen: Vec<Pos2> = pts.iter().map(|q| v.to_screen(*q)).collect();
    match screen.as_slice() {
        [] => {}
        [one] => {
            p.circle_filled(*one, st.width / 2.0, st.color);
        }
        _ => {
            p.circle_filled(screen[0], st.width / 2.0, st.color);
            p.circle_filled(
                *screen.last().unwrap_or(&screen[0]),
                st.width / 2.0,
                st.color,
            );
            p.add(EShape::line(screen, st));
        }
    }
}

/// A dashed frame, for the selected mark and for areas in progress.
pub fn dashed(p: &Painter, r: Rect, c: Color32) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    p.extend(EShape::dashed_line(
        &pts,
        Stroke::new(1.5, Color32::from_black_alpha(140)),
        5.0,
        4.0,
    ));
    p.extend(EShape::dashed_line_with_offset(
        &pts,
        Stroke::new(1.5, c),
        &[5.0],
        &[4.0],
        4.5,
    ));
}

/// The area a mark covers on screen, for the selection frame.
pub fn bounds(p: &Painter, v: &View, m: &Mark) -> Rect {
    let pad = m.width() / 2.0 + 4.0;
    let r = match &m.shape {
        Shape::Arrow { from, to } => Rect::from_two_pos(*from, *to),
        Shape::Box(r) | Shape::Ellipse(r) | Shape::Pixelate(r) => *r,
        Shape::Pen(pts) | Shape::Marker(pts) => Rect::from_points(pts),
        Shape::Text { at, text } => marks::label(*at, text, m.size, &measurer(p)).rect,
        Shape::Step { at, .. } => Rect::from_center_size(*at, egui_vec(2.0, 2.0) * m.size.step()),
    };
    v.rect(r.expand(pad))
}
