use eframe::egui::Color32;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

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

/// A rectangle with round corners. A radius of half the height gives a pill.
pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    // Control point distance for a quarter circle drawn as one cubic.
    let k = r * 0.552_284_8;
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}

pub fn fill(pixmap: &mut Pixmap, path: &Path, color: Rgba) {
    pixmap.fill_path(path, &color.paint(), FillRule::Winding, Transform::identity(), None);
}

pub fn stroke(pixmap: &mut Pixmap, path: &Path, width: f32, color: Rgba) {
    let s = Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
    pixmap.stroke_path(path, &color.paint(), &s, Transform::identity(), None);
}

pub fn circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Rgba) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r.max(0.1)) {
        fill(pixmap, &p, color);
    }
}

/// Scales every pixel, which fades the whole layer.
pub fn fade(pixmap: &mut Pixmap, alpha: f32) {
    if alpha >= 1.0 {
        return;
    }
    for v in pixmap.data_mut() {
        *v = (*v as f32 * alpha).round() as u8;
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// Premultiplied RGBA to the little-endian ARGB8888 that wl_shm takes, which is B, G, R, A in memory.
pub fn to_argb(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<4>().0) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// Source-over of a premultiplied RGBA pixmap onto a wl_shm ARGB8888 buffer (B, G, R, A in memory).
pub fn over_argb(dst: &mut [u8], w: usize, h: usize, src: &Pixmap, x: i32, y: i32) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let data = src.data();
    for sy in 0..sh {
        let dy = y + sy;
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        for sx in 0..sw {
            let dx = x + sx;
            let si = ((sy * sw + sx) * 4) as usize;
            let a = data[si + 3] as u32;
            if dx < 0 || dx >= w as i32 || a == 0 {
                continue;
            }
            let di = (dy as usize * w + dx as usize) * 4;
            let keep = 255 - a;
            let mix = |s: u8, d: u8| (s as u32 + (d as u32 * keep + 127) / 255).min(255) as u8;
            dst[di] = mix(data[si + 2], dst[di]);
            dst[di + 1] = mix(data[si + 1], dst[di + 1]);
            dst[di + 2] = mix(data[si], dst[di + 2]);
            dst[di + 3] = mix(data[si + 3], dst[di + 3]);
        }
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
    fn over_argb_blends_and_clips() {
        let mut dst = vec![0, 0, 255, 255, 0, 0, 255, 255];
        let mut src = Pixmap::new(2, 1).unwrap();
        src.data_mut()[..4].copy_from_slice(&[0, 128, 0, 128]);
        over_argb(&mut dst, 2, 1, &src, 1, 0);
        assert_eq!(&dst[..4], &[0, 0, 255, 255]);
        assert_eq!(&dst[4..], &[0, 128, 127, 255]);
    }

    #[test]
    fn full_coverage_paints_the_color() {
        let mut p = Pixmap::new(2, 1).unwrap();
        blend_coverage(&mut p, &[1.0, 0.0], 2, 1, 0, 0, Rgba(1.0, 0.0, 0.0, 1.0));
        assert_eq!(&p.data()[..8], &[255, 0, 0, 255, 0, 0, 0, 0]);
    }
}
