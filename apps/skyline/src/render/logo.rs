//! Draws a tray app icon in its own colors, cropped to its visible pixels so every logo looks the same size.

use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

use crate::model::Icon;

/// The share of the box the logo's longer side fills. The status icons leave about this much room.
const FILL: f32 = 0.84;

/// Draws `icon` cropped to its visible pixels and centered in a square box.
pub fn draw(pm: &mut Pixmap, icon: &Icon, x: f32, y: f32, size: f32) {
    let (w, h) = (icon.width as usize, icon.height as usize);
    if icon.rgba.len() != w * h * 4 {
        return;
    }
    let Some((x0, y0, x1, y1)) = ink_box(&icon.rgba, w, h) else { return };
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for row in y0..=y1 {
        rgba.extend_from_slice(&icon.rgba[(row * w + x0) * 4..(row * w + x1 + 1) * 4]);
    }
    let Some(size_ok) = IntSize::from_wh(cw as u32, ch as u32) else { return };
    let Some(src) = Pixmap::from_vec(rgba, size_ok) else { return };
    let k = size * FILL / cw.max(ch) as f32;
    let (dx, dy) = (x + (size - cw as f32 * k) / 2.0, y + (size - ch as f32 * k) / 2.0);
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    pm.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
}

/// The box around pixels that are more than faintly visible. Soft shadows at the edge do not count.
fn ink_box(rgba: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] > 25 {
                b = Some(b.map_or((x, y, x, y), |(x0, y0, x1, y1)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y))));
            }
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_skips_clear_and_faint_pixels() {
        let rgba: Vec<u8> = (0..16 * 16)
            .flat_map(|i| {
                let (x, y) = (i % 16, i / 16);
                if (4..12).contains(&x) && (5..9).contains(&y) {
                    [255, 0, 0, 255]
                } else if x == 0 {
                    [0, 0, 0, 10]
                } else {
                    [0; 4]
                }
            })
            .collect();
        assert_eq!(ink_box(&rgba, 16, 16), Some((4, 5, 11, 8)));
    }
}
