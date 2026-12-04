//! The logo, painted in the window, and the tray glyphs as RGBA pixels.

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Stroke, pos2};

/// The stopwatch of assets/icon.svg, drawn into `rect`.
pub fn paint_logo(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| pos2(rect.left() + x * k, rect.top() + y * k);
    let line = Color32::from_rgb(0x72, 0xd0, 0xde);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let s = Stroke::new(2.0 * k, line);
    p.circle_stroke(at(16.0, 17.5), 8.5 * k, s);
    p.line_segment([at(13.5, 6.5), at(18.5, 6.5)], s);
    p.line_segment([at(16.0, 17.5), at(16.0, 12.4)], s);
    p.line_segment([at(16.0, 17.5), at(19.6, 21.1)], Stroke::new(1.8 * k, line.gamma_multiply(0.5)));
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

/// The tray glyph in sizes 32 and 64: a stopwatch, with a filled wedge while the timer runs.
pub fn tray(running: bool) -> Vec<Pixels> {
    let files: [&[u8]; 2] = if running {
        [include_bytes!("../assets/icons/tray-running-32.png"), include_bytes!("../assets/icons/tray-running-64.png")]
    } else {
        [include_bytes!("../assets/icons/tray-idle-32.png"), include_bytes!("../assets/icons/tray-idle-64.png")]
    };
    files.iter().filter_map(|b| decode(b)).collect()
}

pub fn app() -> Option<Pixels> {
    decode(include_bytes!("../assets/icons/soroi-time-256.png"))
}
