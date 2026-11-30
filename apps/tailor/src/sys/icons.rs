//! Icon themes: the list for the picker, and icons from any theme, loaded on a worker thread.
//! The lookup follows Beacon's: theme folders nearest the wanted size first, then inherited themes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

#[derive(Clone, Debug, PartialEq)]
pub struct IconTheme {
    pub name: String,
    pub label: String,
}

pub fn bases(home: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    v.extend(dirs::data_dir().map(|d| d.join("icons")));
    v.push(home.join(".icons"));
    v.extend(super::data_dirs().into_iter().map(|d| d.join("icons")));
    v.dedup();
    v
}

/// Themes that hold app icons. Cursor-only themes and the hicolor fallback are left out.
pub fn themes(home: &Path) -> Vec<IconTheme> {
    let mut v = Vec::new();
    for base in bases(home) {
        for (name, dir) in super::subdirs(&base) {
            if matches!(name.as_str(), "default" | "hicolor" | "locolor") {
                continue;
            }
            let Ok(index) = std::fs::read_to_string(dir.join("index.theme")) else { continue };
            let has_dirs = super::ini::get(&index, "Icon Theme", "Directories").is_some_and(|d| !d.trim().is_empty());
            if !has_dirs {
                continue;
            }
            let label = super::ini::get(&index, "Icon Theme", "Name").unwrap_or_else(|| name.clone());
            v.push(IconTheme { name, label });
        }
    }
    super::sort_unique(&mut v, |t| &t.name);
    v
}

/// A request: theme ("" means the current one), icon name and pixel size.
type Req = (String, String, u32);

pub struct Icons {
    tx: Sender<Req>,
    rx: Receiver<(String, Option<ColorImage>)>,
    loaded: HashMap<String, Option<TextureHandle>>,
    pending: HashSet<String>,
}

fn key(theme: &str, name: &str) -> String {
    format!("{theme}\u{1}{name}")
}

impl Icons {
    pub fn new(ctx: &egui::Context, home: PathBuf, current: String) -> Icons {
        let (tx, worker_rx) = mpsc::channel::<Req>();
        let (worker_tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let bases = bases(&home);
            let mut finders: HashMap<String, Finder> = HashMap::new();
            while let Ok((theme, name, px)) = worker_rx.recv() {
                let pick = if theme.is_empty() { current.clone() } else { theme.clone() };
                let finder = finders.entry(pick.clone()).or_insert_with(|| Finder::new(&bases, &pick));
                let img = finder.find(&name).and_then(|p| load(&p, px));
                if worker_tx.send((key(&theme, &name), img)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Icons { tx, rx, loaded: HashMap::new(), pending: HashSet::new() }
    }

    /// The icon `name` from `theme` ("" for the current theme). None while it loads or when missing.
    pub fn get(&mut self, ctx: &egui::Context, theme: &str, name: &str, size: f32) -> Option<TextureHandle> {
        if name.is_empty() {
            return None;
        }
        let k = key(theme, name);
        if let Some(t) = self.loaded.get(&k) {
            return t.clone();
        }
        if self.pending.insert(k) {
            let px = (size * ctx.pixels_per_point()).round().max(16.0) as u32;
            let _ = self.tx.send((theme.to_string(), name.to_string(), px));
        }
        None
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((k, img)) = self.rx.try_recv() {
            self.pending.remove(&k);
            let tex = img.map(|i| ctx.load_texture(format!("icon:{k}"), i, TextureOptions::LINEAR));
            self.loaded.insert(k, tex);
        }
    }

    pub fn loading(&self) -> bool {
        !self.pending.is_empty()
    }
}

#[derive(Debug)]
struct ThemeDir {
    rel: String,
    size: u32,
    min: u32,
    max: u32,
    scale: u32,
}

struct Theme {
    roots: Vec<PathBuf>,
    dirs: Vec<ThemeDir>,
}

/// Target size for picking theme folders: previews draw at 32 points, up to 2x scale.
const WANT: u32 = 64;

struct Finder {
    themes: Vec<Theme>,
    pixmaps: Vec<PathBuf>,
}

impl Finder {
    fn new(bases: &[PathBuf], name: &str) -> Finder {
        let mut names = vec![name.to_string()];
        let mut themes = Vec::new();
        let mut i = 0;
        while i < names.len() && i < 8 {
            if let Some((theme, inherits)) = read_theme(bases, &names[i]) {
                themes.push(theme);
                for n in inherits {
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
            i += 1;
        }
        if !names.iter().any(|n| n == "hicolor") {
            themes.extend(read_theme(bases, "hicolor").map(|t| t.0));
        }
        let mut pixmaps = vec![PathBuf::from("/usr/share/pixmaps")];
        pixmaps.extend(bases.iter().cloned());
        Finder { themes, pixmaps }
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let p = Path::new(name);
        if p.is_absolute() {
            return p.is_file().then(|| p.to_path_buf());
        }
        let stem = name.strip_suffix(".png").or_else(|| name.strip_suffix(".svg")).unwrap_or(name);
        for theme in &self.themes {
            for dir in &theme.dirs {
                for root in &theme.roots {
                    for ext in ["svg", "png"] {
                        let f = root.join(&dir.rel).join(format!("{stem}.{ext}"));
                        if f.is_file() {
                            return Some(f);
                        }
                    }
                }
            }
        }
        self.pixmaps.iter().flat_map(|d| ["svg", "png"].map(|ext| d.join(format!("{stem}.{ext}")))).find(|f| f.is_file())
    }
}

fn read_theme(bases: &[PathBuf], name: &str) -> Option<(Theme, Vec<String>)> {
    let roots: Vec<PathBuf> = bases.iter().map(|b| b.join(name)).filter(|p| p.is_dir()).collect();
    let index = roots.iter().find_map(|r| std::fs::read_to_string(r.join("index.theme")).ok())?;
    let (dirs, inherits) = parse_index(&index);
    Some((Theme { roots, dirs }, inherits))
}

fn parse_index(text: &str) -> (Vec<ThemeDir>, Vec<String>) {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = n.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            sections.entry(cur.clone()).or_default().insert(k.trim().into(), v.trim().into());
        }
    }
    let head = sections.get("Icon Theme").cloned().unwrap_or_default();
    let list = |k: &str| -> Vec<String> {
        head.get(k).map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
    };
    let mut names = list("Directories");
    names.extend(list("ScaledDirectories"));
    let mut dirs: Vec<ThemeDir> = names
        .into_iter()
        .filter_map(|rel| {
            let s = sections.get(&rel)?;
            let num = |k: &str| s.get(k).and_then(|v| v.parse::<u32>().ok());
            let size = num("Size")?;
            let threshold = num("Threshold").unwrap_or(2);
            let (min, max) = match s.get("Type").map(String::as_str) {
                Some("Scalable") => (num("MinSize").unwrap_or(size), num("MaxSize").unwrap_or(size)),
                Some("Fixed") => (size, size),
                _ => (size.saturating_sub(threshold), size + threshold),
            };
            Some(ThemeDir { rel, size, min, max, scale: num("Scale").unwrap_or(1) })
        })
        .collect();
    dirs.sort_by_key(rank);
    (dirs, list("Inherits"))
}

/// Sort key for a theme folder: distance from the wanted size, larger before smaller, scale 1 first.
fn rank(d: &ThemeDir) -> (u32, bool, u32, u32) {
    let dist = if (d.min * d.scale..=d.max * d.scale).contains(&WANT) { 0 } else { (d.size * d.scale).abs_diff(WANT) };
    (dist, d.size * d.scale < WANT, d.scale, u32::MAX - d.size)
}

fn load(path: &Path, px: u32) -> Option<ColorImage> {
    let data = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e == "svg") { svg(&data, px) } else { png(&data, px) }
}

fn svg(data: &[u8], px: u32) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height());
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let dx = (px as f32 - size.width() * scale) / 2.0;
    let dy = (px as f32 - size.height() * scale) / 2.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy), &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data()))
}

fn png(data: &[u8], px: u32) -> Option<ColorImage> {
    let mut dec = ::png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(::png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba: Vec<u8> = match info.color_type {
        ::png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        ::png::ColorType::Rgb => buf[..w * h * 3].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        ::png::ColorType::GrayscaleAlpha => buf[..w * h * 2].chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        ::png::ColorType::Grayscale => buf[..w * h].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ::png::ColorType::Indexed => return None,
    };
    let pre = premultiply(&rgba);
    let (out, ow, oh) = if w.max(h) > px as usize { shrink(&pre, w, h, px as usize) } else { (pre, w, h) };
    Some(ColorImage::from_rgba_premultiplied([ow, oh], &out))
}

fn premultiply(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(4)
        .flat_map(|c| {
            let a = c[3] as u32;
            [(c[0] as u32 * a / 255) as u8, (c[1] as u32 * a / 255) as u8, (c[2] as u32 * a / 255) as u8, c[3]]
        })
        .collect()
}

/// Box filter down to `target` on the long side. Linear texture filtering alone shimmers on big icons.
pub fn shrink(pre: &[u8], w: usize, h: usize, target: usize) -> (Vec<u8>, usize, usize) {
    let k = w.max(h) as f32 / target as f32;
    let (ow, oh) = (((w as f32 / k).round() as usize).max(1), ((h as f32 / k).round() as usize).max(1));
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        let (y0, y1) = ((oy as f32 * k) as usize, (((oy + 1) as f32 * k) as usize).clamp(1, h));
        for ox in 0..ow {
            let (x0, x1) = ((ox as f32 * k) as usize, (((ox + 1) as f32 * k) as usize).clamp(1, w));
            let mut sum = [0u32; 4];
            let mut n = 0;
            for y in y0..y1.max(y0 + 1) {
                for x in x0..x1.max(x0 + 1) {
                    let i = (y.min(h - 1) * w + x.min(w - 1)) * 4;
                    for c in 0..4 {
                        sum[c] += pre[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = (oy * ow + ox) * 4;
            for c in 0..4 {
                out[o + c] = (sum[c] / n.max(1)) as u8;
            }
        }
    }
    (out, ow, oh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_folders_sort_by_size() {
        let index = "[Icon Theme]\nName=T\nInherits=Adwaita,hicolor\nDirectories=16x16/apps,64x64/apps,scalable/apps\n\n\
                     [16x16/apps]\nSize=16\nType=Fixed\n\n[64x64/apps]\nSize=64\nType=Fixed\n\n\
                     [scalable/apps]\nSize=128\nMinSize=8\nMaxSize=512\nType=Scalable\n";
        let (dirs, inherits) = parse_index(index);
        let order: Vec<&str> = dirs.iter().map(|d| d.rel.as_str()).collect();
        assert_eq!(order, ["scalable/apps", "64x64/apps", "16x16/apps"]);
        assert_eq!(inherits, ["Adwaita", "hicolor"]);
    }
}
