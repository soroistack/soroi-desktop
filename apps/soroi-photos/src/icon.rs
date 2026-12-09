//! The logo, painted in the window, and the tray glyphs as RGBA pixels.

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, pos2};

use crate::tray_menu::Glyph;

/// The picture frame of assets/icon.svg, drawn into `rect`.
pub fn paint_logo(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| pos2(rect.left() + x * k, rect.top() + y * k);
    let line = Color32::from_rgb(0xc6, 0xdc, 0x6e);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let frame = Rect::from_min_max(at(6.0, 8.0), at(26.0, 24.0));
    p.rect_stroke(frame, CornerRadius::same((3.0 * k) as u8), Stroke::new(2.0 * k, line), StrokeKind::Middle);
    p.circle_filled(at(20.5, 13.0), 2.0 * k, line);
    let hills = vec![at(7.5, 22.5), at(13.5, 16.0), at(17.5, 20.0), at(20.0, 17.5), at(24.5, 22.5)];
    p.add(eframe::egui::Shape::line(hills, Stroke::new(1.8 * k, line.gamma_multiply(0.6))));
}

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode(bytes: &[u8]) -> Option<Pixels> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(Pixels { width: info.width, height: info.height, rgba: buf })
}

/// The tray glyph in sizes 32 and 64: a picture frame, with an arrow while it uploads and a mark
/// when it needs the person.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub fn tray(glyph: Glyph) -> Vec<Pixels> {
    let files: [&[u8]; 2] = match glyph {
        Glyph::Idle => [include_bytes!("../assets/icons/tray-idle-32.png"), include_bytes!("../assets/icons/tray-idle-64.png")],
        Glyph::Busy => [include_bytes!("../assets/icons/tray-busy-32.png"), include_bytes!("../assets/icons/tray-busy-64.png")],
        Glyph::Alert => {
            [include_bytes!("../assets/icons/tray-alert-32.png"), include_bytes!("../assets/icons/tray-alert-64.png")]
        }
    };
    files.iter().filter_map(|b| decode(b)).collect()
}

pub fn app() -> Option<Pixels> {
    decode(include_bytes!("../assets/icons/soroi-photos-256.png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_glyphs_decode() {
        for g in [Glyph::Idle, Glyph::Busy, Glyph::Alert] {
            assert_eq!(tray(g).len(), 2);
        }
        assert!(app().is_some());
    }
}
