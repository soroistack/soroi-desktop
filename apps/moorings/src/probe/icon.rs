//! Favicons: PNG, SVG and the PNG images inside ICO files.

use crate::model::Image;

/// Icons are drawn at up to 48 logical pixels.
const WANT: u32 = 96;
const MAX_SIDE: u32 = 1024;

pub fn decode(data: &[u8]) -> Option<Image> {
    if data.starts_with(b"\x89PNG") {
        return png(data);
    }
    if data.starts_with(&[0, 0, 1, 0]) {
        return png(ico(data)?);
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(512)]).into_owned();
    if head.contains("<svg") { svg(data) } else { None }
}

/// The biggest PNG entry of an ICO file.
fn ico(data: &[u8]) -> Option<&[u8]> {
    let count = u16::from_le_bytes([*data.get(4)?, *data.get(5)?]) as usize;
    let word = |o: usize| Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?) as usize);
    (0..count)
        .filter_map(|i| {
            let e = 6 + i * 16;
            let (size, off) = (word(e + 8)?, word(e + 12)?);
            data.get(off..off.checked_add(size)?).filter(|d| d.starts_with(b"\x89PNG"))
        })
        .max_by_key(|d| d.len())
}

fn svg(data: &[u8]) -> Option<Image> {
    let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let k = WANT as f32 / size.width().max(size.height());
    let mut pm = resvg::tiny_skia::Pixmap::new(WANT, WANT)?;
    let (dx, dy) = ((WANT as f32 - size.width() * k) / 2.0, (WANT as f32 - size.height() * k) / 2.0);
    resvg::render(&tree, resvg::tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
    Some(Image { width: WANT, height: WANT, rgba: pm.take() })
}

fn png(data: &[u8]) -> Option<Image> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let src = &buf[..info.buffer_size()];
    let channels = info.color_type.samples();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in src.chunks_exact(channels) {
        let (r, g, b, a) = match px {
            [g] => (*g, *g, *g, 255),
            [g, a] => (*g, *g, *g, *a),
            [r, g, b] => (*r, *g, *b, 255),
            [r, g, b, a, ..] => (*r, *g, *b, *a),
            [] => return None,
        };
        let pm = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        rgba.extend_from_slice(&[pm(r), pm(g), pm(b), a]);
    }
    Some(Image { width: w, height: h, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, 1, 1);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&[255, 0, 0, 128]).unwrap();
        out
    }

    #[test]
    fn png_and_ico() {
        let p = sample();
        assert_eq!(decode(&p).unwrap().rgba, vec![128, 0, 0, 128]);
        let mut ico = vec![0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(p.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&p);
        assert_eq!(decode(&ico).unwrap().width, 1);
    }

    #[test]
    fn svg_and_junk() {
        let s = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 1"><rect width="2" height="1"/></svg>"#;
        assert_eq!(decode(s).unwrap().width, WANT);
        assert_eq!(decode(b"<html>"), None);
        assert_eq!(decode(&[0, 0, 1, 0, 9]), None);
    }
}
