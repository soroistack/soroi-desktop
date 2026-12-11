//! Draws marks on screen from the shapes in `prims.rs`. `render.rs` draws the same shapes into the file.

use eframe::egui::{
    Align2, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape as EShape, Stroke, StrokeKind,
    vec2,
};

use super::marks::{self, Mark, Shape};
use super::prims::{self, Prim};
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

fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn mark(p: &Painter, v: View, m: &Mark, caret: bool) {
    let measure = measurer(p);
    for prim in prims::of(m, &measure) {
        draw(p, v, &prim);
    }
    if caret && let Shape::Text { at, text } = &m.shape {
        let l = marks::label(*at, text, m.size, &measure);
        let (top, last) = l.lines.last().cloned().unwrap_or((*at, String::new()));
        let x = top.x + measure(&last, l.font) + l.font * 0.06;
        let a = v.to_screen(Pos2::new(x, top.y + l.font * 0.12));
        let b = v.to_screen(Pos2::new(x, top.y + l.font * (marks::LINE - 0.12)));
        p.line_segment([a, b], Stroke::new(1.5, marks::on_color(m.color)));
    }
}

fn draw(p: &Painter, v: View, prim: &Prim) {
    let z = v.zoom;
    match prim {
        Prim::Line {
            pts,
            width,
            color,
            round,
        } => {
            let pts: Vec<Pos2> = pts.iter().map(|q| v.to_screen(*q)).collect();
            let w = width * z;
            if *round {
                for q in [pts.first(), pts.last()].into_iter().flatten() {
                    p.circle_filled(*q, w / 2.0, *color);
                }
            }
            if pts.len() >= 2 {
                p.add(EShape::line(pts, Stroke::new(w, *color)));
            }
        }
        Prim::Fill { pts, color } => {
            let pts: Vec<Pos2> = pts.iter().map(|q| v.to_screen(*q)).collect();
            p.add(EShape::mesh(fill_mesh(&pts, *color)));
        }
        Prim::Rect {
            rect,
            radius: r,
            color,
        } => {
            p.rect_filled(v.rect(*rect), radius(r * z), *color);
        }
        Prim::RectStroke {
            rect,
            radius: r,
            width,
            color,
        } => {
            p.rect_stroke(
                v.rect(*rect),
                radius(r * z),
                Stroke::new(width * z, *color),
                StrokeKind::Middle,
            );
        }
        Prim::Ellipse {
            center,
            radius: r,
            width,
            color,
        } => {
            p.add(EShape::ellipse_stroke(
                v.to_screen(*center),
                *r * z,
                Stroke::new(width * z, *color),
            ));
        }
        Prim::Circle { center, r, color } => {
            p.circle_filled(v.to_screen(*center), r * z, *color);
        }
        Prim::Text {
            at,
            text,
            size,
            weight,
            color,
            centered,
        } => {
            let anchor = if *centered {
                Align2::CENTER_CENTER
            } else {
                Align2::LEFT_TOP
            };
            p.text(
                v.to_screen(*at),
                anchor,
                text,
                font(*weight, size * z),
                *color,
            );
        }
    }
}

/// A filled polygon of any simple shape. egui fills only convex paths, so this builds the
/// triangles itself, plus a one point fringe that fades out, for the same smooth edge.
fn fill_mesh(pts: &[Pos2], color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let n = pts.len();
    if n < 3 {
        return mesh;
    }
    for q in pts {
        mesh.colored_vertex(*q, color);
    }
    for [a, b, c] in prims::triangulate(pts) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    let area: f32 = (0..n)
        .map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y)
        .sum();
    let out = if area > 0.0 { 1.0 } else { -1.0 };
    let normal = |a: Pos2, b: Pos2| {
        let d = (b - a).normalized();
        vec2(d.y, -d.x) * out
    };
    for i in 0..n {
        let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let m = normal(prev, cur) + normal(cur, next);
        // Sharp corners like the arrow tip get a long miter. Capped, so the fringe stays thin.
        let m = m * (2.0 / m.length_sq().max(0.25));
        mesh.colored_vertex(
            cur + m.normalized() * m.length().min(3.0),
            Color32::TRANSPARENT,
        );
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (i as u32, j as u32);
        let (oa, ob) = ((n + i) as u32, (n + j) as u32);
        mesh.add_triangle(a, b, ob);
        mesh.add_triangle(a, ob, oa);
    }
    mesh
}

/// A dashed frame, for areas the user is still dragging out.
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

/// The frame around the selected mark.
pub fn selection(p: &Painter, v: View, m: &Mark, c: Color32) {
    let measure = measurer(p);
    let r = v.rect(prims::bounds(&prims::of(m, &measure))).expand(6.0);
    p.rect_stroke(
        r,
        CornerRadius::same(6),
        Stroke::new(1.5, c),
        StrokeKind::Middle,
    );
    for q in [
        r.left_top(),
        r.right_top(),
        r.left_bottom(),
        r.right_bottom(),
    ] {
        let h = Rect::from_center_size(q, vec2(7.0, 7.0));
        p.rect_filled(h, CornerRadius::same(2), Color32::WHITE);
        p.rect_stroke(
            h,
            CornerRadius::same(2),
            Stroke::new(1.2, c),
            StrokeKind::Middle,
        );
    }
}
