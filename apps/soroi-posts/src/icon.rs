//! The logo, painted in the window, and the tray glyphs as RGBA pixels.

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

/// The two cards of assets/icon.svg, drawn into `rect`.
pub fn paint_logo(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(pos2(rect.left() + x * k, rect.top() + y * k), vec2(w * k, h * k))
    };
    let (line, ground) = (Color32::from_rgb(0xff, 0x7e, 0xaa), Color32::from_rgb(0x16, 0x1b, 0x2b));
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), ground);
    let round = CornerRadius::same((2.0 * k) as u8);
    p.rect_stroke(at(6.2, 5.5, 10.0, 20.0), round, Stroke::new(1.4 * k, line.gamma_multiply(0.45)), StrokeKind::Middle);
    p.rect(at(11.5, 10.5, 14.0, 14.0), round, ground, Stroke::new(2.0 * k, line), StrokeKind::Middle);
    p.rect_filled(at(14.5, 14.0, 8.0, 2.0), CornerRadius::same(k as u8), line);
    p.rect_filled(at(14.5, 18.4, 5.0, 2.6), CornerRadius::same(k as u8), line);
}

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode(bytes: &[u8]) -> Option<Pixels> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(Pixels { width: info.width, height: info.height, rgba: buf })
}

/// The tray glyph in sizes 32 and 64: two cards, with a dot while something waits for approval.
pub fn tray(waiting: bool) -> Vec<Pixels> {
    let files: [&[u8]; 2] = if waiting {
        [include_bytes!("../assets/icons/tray-waiting-32.png"), include_bytes!("../assets/icons/tray-waiting-64.png")]
    } else {
        [include_bytes!("../assets/icons/tray-idle-32.png"), include_bytes!("../assets/icons/tray-idle-64.png")]
    };
    files.iter().filter_map(|b| decode(b)).collect()
}

pub fn app() -> Option<Pixels> {
    decode(include_bytes!("../assets/icons/soroi-posts-256.png"))
}
