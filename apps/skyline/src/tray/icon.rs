//! Tray icons: the item's own pixmaps first, else an icon name looked up in the icon themes.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::model::Icon;

/// Icons are drawn at about 16 logical pixels and shrunk with a proper filter, so a bigger source
/// stays sharp at scale 2 and above.
const WANT: u32 = 64;

/// Picks the pixmap closest to WANT (bigger wins over smaller) and converts it from ARGB32 in
/// network byte order to premultiplied RGBA.
pub fn from_pixmaps(list: &[(i32, i32, Vec<u8>)]) -> Option<Icon> {
    let ok = list.iter().filter(|(w, h, d)| *w > 0 && *h > 0 && d.len() >= (*w * *h * 4) as usize);
    let best = ok.min_by_key(|(w, h, _)| {
        let side = (*w).max(*h) as u32;
        if side >= WANT { side - WANT } else { (WANT - side) * 4 }
    })?;
    let (w, h, data) = best;
    let mut rgba = Vec::with_capacity(data.len());
    for px in data.as_chunks::<4>().0.iter().take((*w * *h) as usize) {
        let [a, r, g, b] = *px;
        let pm = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        rgba.extend_from_slice(&[pm(r), pm(g), pm(b), a]);
    }
    Some(Icon { width: *w as u32, height: *h as u32, rgba })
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

/// Finds a file for an icon name: the item's own theme path, then the user's theme, then hicolor.
pub fn find(name: &str, theme_path: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).exists().then(|| PathBuf::from(name));
    }
    let sizes = ["scalable", "48x48", "64x64", "32x32", "128x128", "256x256", "24x24", "22x22", "16x16"];
    let cats = ["apps", "status", "devices", "panel", "actions", "categories"];
    let exts = ["svg", "png"];
    let mut roots: Vec<PathBuf> = Vec::new();
    if !theme_path.is_empty() {
        roots.push(PathBuf::from(theme_path));
    }
    let mut themes = vec![theme().to_string(), "hicolor".into(), "Adwaita".into(), "breeze".into()];
    themes.retain(|t| !t.is_empty());
    for d in data_dirs() {
        for t in &themes {
            roots.push(d.join("icons").join(t));
        }
    }
    for root in &roots {
        for ext in exts {
            let flat = root.join(format!("{name}.{ext}"));
            if flat.exists() {
                return Some(flat);
            }
        }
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

pub fn load(path: &Path) -> Option<Icon> {
    match path.extension()?.to_str()? {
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
    fn picks_the_size_near_64_and_premultiplies() {
        let px = |a: u8, r: u8| [a, r, 0, 0];
        let small = (16, 16, px(255, 255).repeat(256));
        let big = (96, 96, px(128, 255).repeat(96 * 96));
        let icon = from_pixmaps(&[small, big]).unwrap();
        assert_eq!((icon.width, icon.height), (96, 96));
        assert_eq!(&icon.rgba[..4], &[128, 0, 0, 128]);
    }

    #[test]
    fn skips_broken_pixmaps() {
        assert_eq!(from_pixmaps(&[(16, 16, vec![0; 10])]), None);
    }
}
