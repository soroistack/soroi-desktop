//! The logo, painted in the window, and the tray glyphs as RGBA pixels.

use eframe::egui::{Color32, CornerRadius, Painter, Rect, Shape, Stroke, pos2};

/// The megaphone of assets/icon.svg, drawn into `rect`.
pub fn paint_logo(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| pos2(rect.left() + x * k, rect.top() + y * k);
    let line = Color32::from_rgb(0x4f, 0xc4, 0x7e);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let s = Stroke::new(2.0 * k, line);
    let body = [(7.0, 12.5), (11.5, 12.5), (21.0, 7.5), (21.0, 24.5), (11.5, 19.5), (7.0, 19.5)];
    p.add(Shape::closed_line(body.map(|(x, y)| at(x, y)).to_vec(), s));
    p.line_segment([at(11.5, 20.0), at(13.1, 25.0)], s);
    p.line_segment([at(24.5, 13.0), at(24.5, 19.0)], Stroke::new(2.0 * k, line.gamma_multiply(0.55)));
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

/// The tray glyph in sizes 32 and 64: a megaphone, with a dot while something waits for approval.
pub fn tray(waiting: bool) -> Vec<Pixels> {
    let files: [&[u8]; 2] = if waiting {
        [include_bytes!("../assets/icons/tray-waiting-32.png"), include_bytes!("../assets/icons/tray-waiting-64.png")]
    } else {
        [include_bytes!("../assets/icons/tray-idle-32.png"), include_bytes!("../assets/icons/tray-idle-64.png")]
    };
    files.iter().filter_map(|b| decode(b)).collect()
}

pub fn app() -> Option<Pixels> {
    decode(include_bytes!("../assets/icons/soroi-ads-256.png"))
}
