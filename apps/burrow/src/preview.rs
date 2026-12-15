//! Previews for the details panel. Images and text load on a thread, so arrow keys stay fast in big folders.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::fs::{Entry, Kind, archive};
use crate::search::text::MAX_BYTES;

const MAX_IMAGE_BYTES: u64 = 80 << 20;
const MAX_SIDE: u32 = 720;
const TEXT_BYTES: usize = 24 << 10;
const TEXT_LINES: usize = 300;
/// The panel shows about 50. A minified file has its text on one line.
const LINE_CHARS: usize = 400;
/// Lines shown above the line of a text match.
const ABOVE: usize = 4;

pub enum Preview {
    None,
    Loading,
    Image { tex: TextureHandle, w: u32, h: u32 },
    /// `hit` is the place in `lines` of the text match.
    Text { lines: Vec<String>, more: bool, hit: Option<usize> },
}

enum Loaded {
    None,
    Image(ColorImage, u32, u32),
    Text(Vec<String>, bool, Option<usize>),
}

#[derive(Default)]
pub struct Previewer {
    key: Option<(PathBuf, i64, u64, Option<usize>)>,
    rx: Option<Receiver<Loaded>>,
    pub current: Option<Preview>,
}

impl Previewer {
    /// Starts loading `e`, unless it is already shown. `None` clears the preview. Text starts near `line`.
    pub fn want(&mut self, ctx: &egui::Context, e: Option<&Entry>, line: Option<usize>) {
        let key = e.map(|e| (e.path.clone(), e.modified, e.size, line));
        if key == self.key {
            return;
        }
        self.key = key;
        self.rx = None;
        let Some(e) = e else {
            self.current = None;
            return;
        };
        let kind = match kind_of(e) {
            // A file that matched by its text is text.
            What::Nothing if line.is_some() => What::Text,
            k => k,
        };
        if kind == What::Nothing {
            self.current = Some(Preview::None);
            return;
        }
        self.current = Some(Preview::Loading);
        let (tx, rx) = mpsc::channel();
        let (path, size) = (e.path.clone(), e.size);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let out = match kind {
                What::Image => image(&path),
                What::Text => text(&path, line),
                What::Archive => match archive::contents(&path, size, TEXT_LINES) {
                    Some((lines, more)) => Loaded::Text(lines, more, None),
                    None => Loaded::None,
                },
                What::Nothing => Loaded::None,
            };
            let _ = tx.send(out);
            ctx2.request_repaint();
        });
        self.rx = Some(rx);
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let Ok(l) = rx.try_recv() else { return };
        self.rx = None;
        self.current = Some(match l {
            Loaded::None => Preview::None,
            Loaded::Text(lines, more, hit) => Preview::Text { lines, more, hit },
            Loaded::Image(img, w, h) => {
                let tex = ctx.load_texture("burrow-preview", img, TextureOptions::LINEAR);
                Preview::Image { tex, w, h }
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum What {
    Nothing,
    Image,
    Text,
    /// The list of files inside.
    Archive,
}

pub fn kind_of(e: &Entry) -> What {
    if e.dir || e.broken {
        return What::Nothing;
    }
    let ext = e.name.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
    match e.kind {
        Kind::Image if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp") && e.size <= MAX_IMAGE_BYTES => What::Image,
        Kind::Text | Kind::Code => What::Text,
        Kind::Archive if archive::is_archive(&e.name) => What::Archive,
        // Files without an extension are often text: READMEs, configs, scripts.
        Kind::Other | Kind::Program if e.size < 1 << 20 => What::Text,
        _ => What::Nothing,
    }
}

fn image(path: &Path) -> Loaded {
    let decoded = image::ImageReader::open(path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.decode().ok());
    let Some(img) = decoded else { return Loaded::None };
    let (w, h) = (img.width(), img.height());
    let small = if w > MAX_SIDE || h > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let rgba = small.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Loaded::Image(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), w, h)
}

/// The first lines of a text file, or the ones around `line`. A NUL byte means a binary file, which gets no preview.
fn text(path: &Path, line: Option<usize>) -> Loaded {
    let Ok(f) = std::fs::File::open(path) else { return Loaded::None };
    let max = if line.is_some() { MAX_BYTES as usize } else { TEXT_BYTES };
    let mut buf = Vec::with_capacity(TEXT_BYTES);
    if f.take(max as u64 + 1).read_to_end(&mut buf).is_err() || buf.contains(&0) {
        return Loaded::None;
    }
    let mut more = buf.len() > max;
    buf.truncate(max);
    let s = String::from_utf8_lossy(&buf);
    let skip = line.map_or(0, |l| l.saturating_sub(ABOVE + 1));
    let mut lines: Vec<String> = s.lines().skip(skip).take(TEXT_LINES + 1).map(|l| l.chars().take(LINE_CHARS).collect::<String>().replace('\t', "    ")).collect();
    if lines.len() > TEXT_LINES {
        lines.truncate(TEXT_LINES);
        more = true;
    }
    // The file can change after the search, so the line may be gone.
    let hit = line.map(|l| l - 1 - skip).filter(|&h| h < lines.len());
    Loaded::Text(lines, more, hit)
}
