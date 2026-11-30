//! Notification images: the `image-data` hint, a file path, or an icon name looked up in the icon
//! themes. The theme lookup and the loaders come from Skyline's tray icons.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Icons are drawn at 40 logical pixels; this size stays sharp at scale 2.
const WANT: u32 = 96;

/// Premultiplied RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The `image-data` hint: (width, height, rowstride, has_alpha, bits_per_sample, channels, data),
/// straight RGB or RGBA rows. Only 8 bits per sample exist in practice.
pub fn from_image_data(
    w: i32,
    h: i32,
    stride: i32,
    alpha: bool,
    bits: i32,
    channels: i32,
    data: &[u8],
) -> Option<Icon> {
    if w <= 0 || h <= 0 || bits != 8 || channels != if alpha { 4 } else { 3 } {
        return None;
    }
    let (w, h, stride, ch) = (w as usize, h as usize, stride as usize, channels as usize);
    if stride < w * ch || data.len() < stride * (h - 1) + w * ch {
        return None;
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for px in data[row * stride..row * stride + w * ch].chunks_exact(ch) {
            let a = if ch == 4 { px[3] } else { 255 };
            let pm = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
            rgba.extend_from_slice(&[pm(px[0]), pm(px[1]), pm(px[2]), a]);
        }
    }
    Some(Icon { width: w as u32, height: h as u32, rgba })
}

fn theme() -> &'static str {
    static THEME: OnceLock<String> = OnceLock::new();
    THEME.get_or_init(|| {
        Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "icon-theme"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string())
            .unwrap_or_default()
    })
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = dirs::data_dir() {
        v.push(d);
    }
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v
}

/// Finds a file for an icon name or a `file://` URI: the user's theme, then hicolor, then pixmaps.
pub fn find(name: &str) -> Option<PathBuf> {
    let name = name.strip_prefix("file://").unwrap_or(name);
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        return Path::new(name).exists().then(|| PathBuf::from(name));
    }
    let sizes = ["scalable", "48x48", "64x64", "128x128", "256x256", "32x32", "24x24", "22x22", "16x16"];
    let cats = ["apps", "status", "devices", "categories", "actions", "places", "mimetypes"];
    let exts = ["svg", "png"];
    let mut themes = vec![theme().to_string(), "hicolor".into(), "Adwaita".into(), "breeze".into()];
    themes.retain(|t| !t.is_empty());
    let mut roots: Vec<PathBuf> = Vec::new();
    for d in data_dirs() {
        for t in &themes {
            roots.push(d.join("icons").join(t));
        }
    }
    for root in &roots {
        for size in sizes {
            for cat in cats {
                for ext in exts {
                    for p in [root.join(size).join(cat), root.join(cat).join(size)] {
                        let f = p.join(format!("{name}.{ext}"));
                        if f.exists() {
                            return Some(f);
                        }
                    }
                }
            }
        }
    }
    data_dirs()
        .into_iter()
        .map(|d| d.join("pixmaps"))
        .flat_map(|d| exts.map(|e| d.join(format!("{name}.{e}"))))
        .find(|f| f.exists())
}

/// The icon name in a desktop file, for apps that send only their desktop entry.
pub fn for_desktop_entry(entry: &str) -> Option<String> {
    if entry.is_empty() || entry.contains('/') {
        return None;
    }
    let file = data_dirs()
        .into_iter()
        .map(|d| d.join("applications").join(format!("{entry}.desktop")))
        .find(|f| f.exists())?;
    let text = std::fs::read_to_string(file).ok()?;
    let name = text.lines().find_map(|l| l.strip_prefix("Icon="))?.trim().to_string();
    (!name.is_empty()).then_some(name)
}

pub fn load(path: &Path) -> Option<Icon> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "svg" => load_svg(path),
        "png" => load_png(path),
        _ => None,
    }
}

fn load_svg(path: &Path) -> Option<Icon> {
    let data = std::fs::read(path).ok()?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let k = WANT as f32 / size.width().max(size.height());
    let mut pm = resvg::tiny_skia::Pixmap::new(WANT, WANT)?;
    let dx = (WANT as f32 - size.width() * k) / 2.0;
    let dy = (WANT as f32 - size.height() * k) / 2.0;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
    Some(Icon { width: WANT, height: WANT, rgba: pm.take() })
}

fn load_png(path: &Path) -> Option<Icon> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let src = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let push = |rgba: &mut Vec<u8>, r: u8, g: u8, b: u8, a: u8| {
        let pm = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        rgba.extend_from_slice(&[pm(r), pm(g), pm(b), a]);
    };
    match info.color_type {
        png::ColorType::Rgba => src.as_chunks::<4>().0.iter().for_each(|p| push(&mut rgba, p[0], p[1], p[2], p[3])),
        png::ColorType::Rgb => src.as_chunks::<3>().0.iter().for_each(|p| push(&mut rgba, p[0], p[1], p[2], 255)),
        png::ColorType::GrayscaleAlpha => {
            src.as_chunks::<2>().0.iter().for_each(|p| push(&mut rgba, p[0], p[0], p[0], p[1]))
        }
        png::ColorType::Grayscale => src.iter().for_each(|&g| push(&mut rgba, g, g, g, 255)),
        png::ColorType::Indexed => return None,
    }
    Some(Icon { width: w, height: h, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_data_with_row_padding_premultiplies() {
        // 2x1 RGBA with 4 bytes of padding at the end of the row.
        let data = [255, 0, 0, 128, 0, 255, 0, 255, 9, 9, 9, 9];
        let icon = from_image_data(2, 1, 12, true, 8, 4, &data).unwrap();
        assert_eq!(icon.rgba, vec![128, 0, 0, 128, 0, 255, 0, 255]);
        let rgb = from_image_data(1, 1, 3, false, 8, 3, &[1, 2, 3]).unwrap();
        assert_eq!(rgb.rgba, vec![1, 2, 3, 255]);
    }

    #[test]
    fn rejects_short_or_odd_data() {
        assert_eq!(from_image_data(2, 2, 8, true, 8, 4, &[0; 10]), None);
        assert_eq!(from_image_data(1, 1, 2, false, 16, 3, &[0; 6]), None);
        assert_eq!(find("file://"), None);
    }
}
