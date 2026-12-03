//! Draws a colored tray icon as a one-color glyph, so app icons match the status icons.

use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

use super::paint::Rgba;
use crate::model::Icon;

/// The share of the box the glyph's longer side fills. The status icons leave about this much room.
const FILL: f32 = 0.84;

/// Draws `icon` in `color`, cropped to its visible pixels and centered in a square box.
pub fn draw(pm: &mut Pixmap, icon: &Icon, x: f32, y: f32, size: f32, color: Rgba) {
    let (w, h) = (icon.width as usize, icon.height as usize);
    let cov = coverage(icon);
    if cov.len() != w * h {
        return;
    }
    let Some((x0, y0, x1, y1)) = ink_box(&cov, w, h) else { return };
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for row in y0..=y1 {
        for col in x0..=x1 {
            let a = cov[row * w + col] * color.3;
            rgba.extend([color.0 * a, color.1 * a, color.2 * a, a].map(|v| (v * 255.0).round() as u8));
        }
    }
    let Some(size_ok) = IntSize::from_wh(cw as u32, ch as u32) else { return };
    let Some(src) = Pixmap::from_vec(rgba, size_ok) else { return };
    let k = size * FILL / cw.max(ch) as f32;
    let (dx, dy) = (x + (size - cw as f32 * k) / 2.0, y + (size - ch as f32 * k) / 2.0);
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    pm.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
}

/// How much of each pixel belongs to the glyph, from 0 to 1. Most logos are a shape on a clear
/// background, and the shape is the glyph. A badge (a colored disc or tile with a symbol on it,
/// like Telegram) would be a plain blob, so there the symbol is the glyph.
fn coverage(icon: &Icon) -> Vec<f32> {
    let px = icon.rgba.as_chunks::<4>().0;
    match badge_color(px, icon.width as usize) {
        None => px.iter().map(|p| p[3] as f32 / 255.0).collect(),
        // The badge's soft edge would draw a faint ring around the symbol, so only solid pixels count.
        Some(bg) => px.iter().map(|p| ((p[3] as f32 / 255.0 - 0.75) * 4.0).clamp(0.0, 1.0) * contrast(straight(p), bg)).collect(),
    }
}

/// 0 for the badge color and its gradient, 1 for a clearly different symbol.
fn contrast(c: [f32; 3], bg: [f32; 3]) -> f32 {
    ((distance(c, bg) - 0.18) * 4.0).clamp(0.0, 1.0)
}

/// The badge color: the median color of a solid shape that carries a second, different shape.
fn badge_color(px: &[[u8; 4]], w: usize) -> Option<[f32; 3]> {
    if w == 0 {
        return None;
    }
    let solid: Vec<[f32; 3]> = px.iter().filter(|p| p[3] > 200).map(straight).collect();
    let cov: Vec<f32> = px.iter().map(|p| if p[3] > 200 { 1.0 } else { 0.0 }).collect();
    let (x0, y0, x1, y1) = ink_box(&cov, w, px.len() / w)?;
    let area = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
    // A disc fills 79 % of its box. Logos without a badge fill far less.
    if (solid.len() as f32) < area * 0.6 {
        return None;
    }
    let bg = [0, 1, 2].map(|i| {
        let mut v: Vec<f32> = solid.iter().map(|c| c[i]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    });
    let symbol = solid.iter().filter(|c| contrast(**c, bg) > 0.5).count() as f32 / solid.len() as f32;
    (0.04..0.5).contains(&symbol).then_some(bg)
}

fn ink_box(cov: &[f32], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        for x in 0..w {
            if cov[y * w + x] > 0.1 {
                b = Some(b.map_or((x, y, x, y), |(x0, y0, x1, y1)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y))));
            }
        }
    }
    b
}

fn straight(p: &[u8; 4]) -> [f32; 3] {
    let a = p[3] as f32;
    if a == 0.0 {
        return [0.0; 3];
    }
    [p[0], p[1], p[2]].map(|v| (v as f32 / a).min(1.0))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(f: impl Fn(usize, usize) -> [u8; 4]) -> Icon {
        let rgba = (0..16 * 16).flat_map(|i| f(i % 16, i / 16)).collect();
        Icon { width: 16, height: 16, rgba }
    }

    #[test]
    fn a_plain_shape_is_its_own_glyph() {
        let i = icon(|x, _| if (4..12).contains(&x) { [255, 0, 0, 255] } else { [0; 4] });
        let cov = coverage(&i);
        assert_eq!(cov[8], 1.0);
        assert_eq!(cov[0], 0.0);
    }

    #[test]
    fn a_badge_keeps_only_its_symbol() {
        let blue = [30, 140, 220, 255];
        let i = icon(|x, y| if (6..10).contains(&x) && (6..10).contains(&y) { [255; 4] } else { blue });
        let cov = coverage(&i);
        assert!(cov[8 * 16 + 8] > 0.9);
        assert!(cov[0] < 0.1);
    }
}
