use eframe::egui::Color32;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

/// A straight (not premultiplied) color with components from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub fn of(c: Color32) -> Rgba {
        Rgba(c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0)
    }

    pub fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }

    pub fn mix(self, other: Rgba, t: f32) -> Rgba {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rgba(l(self.0, other.0), l(self.1, other.1), l(self.2, other.2), l(self.3, other.3))
    }

    fn paint(self) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(
            (self.0 * 255.0).round() as u8,
            (self.1 * 255.0).round() as u8,
            (self.2 * 255.0).round() as u8,
            (self.3.clamp(0.0, 1.0) * 255.0).round() as u8,
        );
        p.anti_alias = true;
        p
    }
}

/// Source-over of one color through a coverage mask, onto premultiplied RGBA.
pub fn blend_coverage(pixmap: &mut Pixmap, cov: &[f32], w: usize, h: usize, ox: i32, oy: i32, color: Rgba) {
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let data = pixmap.data_mut();
    for y in 0..h as i32 {
        let py = oy + y;
        if py < 0 || py >= ph {
            continue;
        }
        for x in 0..w as i32 {
            let px = ox + x;
            let c = cov[y as usize * w + x as usize];
            if px < 0 || px >= pw || c <= 0.0 {
                continue;
            }
            let a = c * color.3;
            let i = ((py * pw + px) * 4) as usize;
            let d = &mut data[i..i + 4];
            let keep = 1.0 - a;
            d[0] = (color.0 * a * 255.0 + d[0] as f32 * keep).round() as u8;
            d[1] = (color.1 * a * 255.0 + d[1] as f32 * keep).round() as u8;
            d[2] = (color.2 * a * 255.0 + d[2] as f32 * keep).round() as u8;
            d[3] = (a * 255.0 + d[3] as f32 * keep).round() as u8;
        }
    }
}

/// A rectangle with its own radius per corner: top-left, top-right, bottom-right, bottom-left.
pub fn rounded4(x: f32, y: f32, w: f32, h: f32, r: [f32; 4]) -> Option<Path> {
    let lim = (w / 2.0).min(h / 2.0);
    let [tl, tr, br, bl] = r.map(|v| v.min(lim).max(0.0));
    let k = 0.552_284_8;
    let mut b = PathBuilder::new();
    b.move_to(x + tl, y);
    b.line_to(x + w - tr, y);
    b.cubic_to(x + w - tr + tr * k, y, x + w, y + tr - tr * k, x + w, y + tr);
    b.line_to(x + w, y + h - br);
    b.cubic_to(x + w, y + h - br + br * k, x + w - br + br * k, y + h, x + w - br, y + h);
    b.line_to(x + bl, y + h);
    b.cubic_to(x + bl - bl * k, y + h, x, y + h - bl + bl * k, x, y + h - bl);
    b.line_to(x, y + tl);
    b.cubic_to(x, y + tl - tl * k, x + tl - tl * k, y, x + tl, y);
    b.close();
    b.finish()
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    rounded4(x, y, w, h, [r; 4])
}

pub fn fill(pixmap: &mut Pixmap, path: &Path, color: Rgba) {
    pixmap.fill_path(path, &color.paint(), FillRule::Winding, Transform::identity(), None);
}

pub fn stroke(pixmap: &mut Pixmap, path: &Path, width: f32, color: Rgba) {
    let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    pixmap.stroke_path(path, &color.paint(), &s, Transform::identity(), None);
}

pub fn circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Rgba) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r.max(0.1)) {
        fill(pixmap, &p, color);
    }
}

/// Draws a premultiplied RGBA image scaled into a square box, with bilinear filtering.
pub fn image(pixmap: &mut Pixmap, icon: &crate::model::Icon, x: f32, y: f32, size: f32, opacity: f32) {
    let (w, h) = (icon.width, icon.height);
    let Some(size_ok) = tiny_skia::IntSize::from_wh(w, h) else { return };
    let Some(src) = Pixmap::from_vec(icon.rgba.clone(), size_ok) else { return };
    let k = size / w.max(h) as f32;
    let (dx, dy) = (x + (size - w as f32 * k) / 2.0, y + (size - h as f32 * k) / 2.0);
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity, ..Default::default() };
    pixmap.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
}

/// Premultiplied RGBA to the little-endian ARGB8888 that wl_shm takes, which is B, G, R, A in memory.
pub fn to_argb(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<4>().0) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_swaps_red_and_blue() {
        let mut out = [0u8; 4];
        to_argb(&[10, 20, 30, 255], &mut out);
        assert_eq!(out, [30, 20, 10, 255]);
    }

    #[test]
    fn square_corners_stay_square() {
        let p = rounded4(0.0, 0.0, 10.0, 10.0, [5.0, 0.0, 0.0, 5.0]).unwrap();
        let mut pm = Pixmap::new(10, 10).unwrap();
        fill(&mut pm, &p, Rgba(1.0, 1.0, 1.0, 1.0));
        let alpha = |x: u32, y: u32| pm.pixel(x, y).unwrap().alpha();
        assert_eq!(alpha(9, 0), 255);
        assert_eq!(alpha(0, 0), 0);
    }
}
