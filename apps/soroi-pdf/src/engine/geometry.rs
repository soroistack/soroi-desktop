//! The map between a page's display space (points, y down, after the page's own rotation) and its
//! PDF user space. PDFium knows it through FPDF_DeviceToPage; this keeps it as an affine map.

use pdfium_render::prelude::*;

/// (x, y) → (a·x + c·y + e, b·x + d·y + f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    /// The map of an unrotated page `h` points high with its origin at the bottom left.
    pub fn flip(h: f32) -> Affine {
        Affine { a: 1.0, b: 0.0, c: 0.0, d: -1.0, e: 0.0, f: h }
    }

    pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [self.a * p[0] + self.c * p[1] + self.e, self.b * p[0] + self.d * p[1] + self.f]
    }

    /// Applies only the linear part, for directions.
    pub fn dir(&self, v: [f32; 2]) -> [f32; 2] {
        [self.a * v[0] + self.c * v[1], self.b * v[0] + self.d * v[1]]
    }

    pub fn inverse(&self) -> Affine {
        let det = self.a * self.d - self.b * self.c;
        let det = if det.abs() < 1e-9 { 1.0 } else { det };
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) }
    }

    /// The box around a PDF rect (left, bottom, right, top) after this map, as x, y, width, height.
    pub fn rect_of(&self, l: f32, b: f32, r: f32, t: f32) -> [f32; 4] {
        let pts = [self.apply([l, b]), self.apply([r, b]), self.apply([l, t]), self.apply([r, t])];
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for [x, y] in pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        [x0, y0, x1 - x0, y1 - y0]
    }
}

/// Asks PDFium where three corners of the display land in user space, at 100 pixels per point, so
/// the integer pixels of FPDF_DeviceToPage lose no precision.
pub fn to_user(page: &PdfPage, w: f32, h: f32) -> Option<Affine> {
    const S: f32 = 100.0;
    let config = PdfRenderConfig::new().scale_page_by_factor(S);
    let (wp, hp) = ((w * S) as i32, (h * S) as i32);
    if wp <= 0 || hp <= 0 {
        return None;
    }
    let at = |x: i32, y: i32| page.pixels_to_points(x, y, &config).ok().map(|(px, py)| [px.value, py.value]);
    let (o, rx, dy) = (at(0, 0)?, at(wp, 0)?, at(0, hp)?);
    let (sx, sy) = (wp as f32 / S, hp as f32 / S);
    Some(Affine { a: (rx[0] - o[0]) / sx, b: (rx[1] - o[1]) / sx, c: (dy[0] - o[0]) / sy, d: (dy[1] - o[1]) / sy, e: o[0], f: o[1] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_the_map() {
        let m = Affine { a: 0.0, b: 1.0, c: 1.0, d: 0.0, e: 10.0, f: 20.0 };
        let p = m.inverse().apply(m.apply([3.0, 4.0]));
        assert!((p[0] - 3.0).abs() < 1e-4 && (p[1] - 4.0).abs() < 1e-4);
        assert_eq!(Affine::flip(100.0).rect_of(10.0, 80.0, 30.0, 90.0), [10.0, 10.0, 20.0, 10.0]);
    }
}
