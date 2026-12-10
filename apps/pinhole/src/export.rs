//! Optimizes and converts images to JPEG, WebP or PNG. New files never replace the originals.

use std::fs::OpenOptions;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, GenericImageView};

use crate::picture::upright;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// JPEG stays JPEG and WebP stays WebP. Other types become PNG.
    Keep,
    Jpeg,
    Webp,
    Png,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Keep, Format::Jpeg, Format::Webp, Format::Png];

    pub fn key(self) -> &'static str {
        match self {
            Format::Keep => "keep",
            Format::Jpeg => "jpeg",
            Format::Webp => "webp",
            Format::Png => "png",
        }
    }

    pub fn from_key(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "keep" | "same" => Some(Format::Keep),
            "jpeg" | "jpg" => Some(Format::Jpeg),
            "webp" => Some(Format::Webp),
            "png" => Some(Format::Png),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Keep => "Same type",
            Format::Jpeg => "JPEG",
            Format::Webp => "WebP",
            Format::Png => "PNG",
        }
    }

    /// The type a file gets. Never `Keep`.
    pub fn resolve(self, src: &Path) -> Format {
        if self != Format::Keep {
            return self;
        }
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "jfif" => Format::Jpeg,
            "webp" => Format::Webp,
            _ => Format::Png,
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Keep | Format::Png => "png",
        }
    }

    /// PNG is lossless, so it has no quality.
    pub fn has_quality(self) -> bool {
        self != Format::Png
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub format: Format,
    /// 1 to 100. WebP at 100 is lossless.
    pub quality: u8,
    /// The longest side in pixels. 0 keeps the size. Images never grow.
    pub max_side: u32,
}

impl Default for Recipe {
    fn default() -> Self {
        Recipe {
            format: Format::Keep,
            quality: 80,
            max_side: 0,
        }
    }
}

pub const SIZES: [u32; 5] = [0, 3840, 2560, 1920, 1280];

/// Decodes, shrinks and encodes one image. Returns the new file's bytes and type.
pub fn encode(src: &Path, r: &Recipe) -> Result<(Vec<u8>, Format), String> {
    if animated(src) {
        return Err("Animations are not converted".into());
    }
    let img = shrink(upright(src)?, r.max_side);
    let f = r.format.resolve(src);
    let bytes = match f {
        Format::Jpeg => jpeg(&img, r.quality)?,
        Format::Webp => webp(&img, r.quality)?,
        Format::Keep | Format::Png => png(&img)?,
    };
    Ok((bytes, f))
}

fn shrink(img: DynamicImage, max_side: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    if max_side == 0 || w.max(h) <= max_side {
        return img;
    }
    img.resize(max_side, max_side, FilterType::Lanczos3)
}

/// JPEG has no transparency. Transparent parts turn white, like on a web page.
fn jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    let (w, h) = img.dimensions();
    let (Ok(w16), Ok(h16)) = (u16::try_from(w), u16::try_from(h)) else {
        return Err("JPEG allows at most 65535 pixels per side".into());
    };
    let mut out = Vec::new();
    let mut enc = Encoder::new(&mut out, quality.clamp(1, 100));
    enc.set_progressive(true);
    enc.set_optimized_huffman_tables(true);
    // Full color detail at high quality keeps red text and thin lines sharp.
    if quality >= 90 {
        enc.set_sampling_factor(SamplingFactor::F_1_1);
    }
    let r = if img.color().has_color() || img.color().has_alpha() {
        enc.encode(&flatten(img), w16, h16, ColorType::Rgb)
    } else {
        enc.encode(img.to_luma8().as_raw(), w16, h16, ColorType::Luma)
    };
    r.map_err(|e| e.to_string())?;
    Ok(out)
}

fn flatten(img: &DynamicImage) -> Vec<u8> {
    if !img.color().has_alpha() {
        return img.to_rgb8().into_raw();
    }
    img.to_rgba8()
        .pixels()
        .flat_map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        })
        .collect()
}

fn webp(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = img.dimensions();
    if w > 16383 || h > 16383 {
        return Err("WebP allows at most 16383 pixels per side".into());
    }
    let alpha = img.color().has_alpha();
    let buf = if alpha {
        img.to_rgba8().into_raw()
    } else {
        img.to_rgb8().into_raw()
    };
    let enc = if alpha {
        webp::Encoder::from_rgba(&buf, w, h)
    } else {
        webp::Encoder::from_rgb(&buf, w, h)
    };
    let lossless = quality >= 100;
    let mem = enc
        .encode_simple(lossless, quality.clamp(1, 100) as f32)
        .map_err(|e| format!("WebP: {e:?}"))?;
    Ok(mem.to_vec())
}

/// Lossless. oxipng picks the smallest color type, bit depth and filters.
fn png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    use oxipng::{BitDepth, ColorType, Options, RawImage, StripChunks};
    let (w, h) = img.dimensions();
    let deep = matches!(
        img,
        DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
            | DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
    );
    let (depth, data) = if deep {
        let px = img.to_rgba16().into_raw();
        (
            BitDepth::Sixteen,
            px.iter().flat_map(|v| v.to_be_bytes()).collect(),
        )
    } else {
        (BitDepth::Eight, img.to_rgba8().into_raw())
    };
    let raw = RawImage::new(w, h, ColorType::RGBA, depth, data).map_err(|e| e.to_string())?;
    let mut opts = Options::from_preset(2);
    opts.strip = StripChunks::Safe;
    raw.create_optimized_png(&opts).map_err(|e| e.to_string())
}

/// True for GIF and WebP files with more than one frame.
fn animated(src: &Path) -> bool {
    let Ok(file) = std::fs::File::open(src).map(BufReader::new) else {
        return false;
    };
    let format = image::ImageReader::new(file)
        .with_guessed_format()
        .ok()
        .and_then(|r| r.format());
    let file = || std::fs::File::open(src).ok().map(BufReader::new);
    match format {
        Some(image::ImageFormat::Gif) => file()
            .and_then(|f| image::codecs::gif::GifDecoder::new(f).ok())
            .is_some_and(|d| d.into_frames().take(2).count() > 1),
        Some(image::ImageFormat::WebP) => file()
            .and_then(|f| image::codecs::webp::WebPDecoder::new(f).ok())
            .is_some_and(|d| d.has_animation()),
        _ => false,
    }
}

/// A free name in `dir`: "photo.webp", else "photo-optimized.webp", then "photo-optimized-2.webp".
pub fn target(src: &Path, f: Format, dir: &Path) -> PathBuf {
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let ext = f.ext();
    let plain = dir.join(format!("{stem}.{ext}"));
    if !plain.exists() {
        return plain;
    }
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}-optimized.{ext}")),
            n => dir.join(format!("{stem}-optimized-{n}.{ext}")),
        })
        .find(|p| !p.exists())
        .expect("the range never ends")
}

/// Where new files go: next to one image, or in an "Optimized" folder next to many.
pub fn out_dir(src: &Path, many: bool) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    if many {
        dir.join("Optimized")
    } else {
        dir.to_path_buf()
    }
}

pub struct Saved {
    pub path: PathBuf,
    pub before: u64,
    pub after: u64,
}

/// Converts one file and writes the result. Never replaces an existing file.
pub fn convert(src: &Path, r: &Recipe, dir: &Path) -> Result<Saved, String> {
    let before = std::fs::metadata(src).map_err(|e| e.to_string())?.len();
    let (bytes, f) = encode(src, r)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
    // create_new fails when another file took the name in the meantime. Then the next name is tried.
    for _ in 0..5 {
        let path = target(src, f, dir);
        let file = OpenOptions::new().write(true).create_new(true).open(&path);
        match file {
            Ok(mut file) => {
                file.write_all(&bytes)
                    .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
                return Ok(Saved {
                    path,
                    before,
                    after: bytes.len() as u64,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot write {}: {e}", path.display())),
        }
    }
    Err("Cannot find a free file name".into())
}

/// A batch that runs on worker threads. The dialog polls it.
pub struct Job {
    pub total: usize,
    pub saved: Vec<Saved>,
    pub failed: Vec<(PathBuf, String)>,
    pub stopped: bool,
    pub finished: bool,
    stop: Arc<AtomicBool>,
    rx: Receiver<(PathBuf, Result<Saved, String>)>,
}

impl Job {
    pub fn start(ctx: &egui::Context, files: Vec<PathBuf>, r: Recipe) -> Job {
        let many = files.len() > 1;
        let total = files.len();
        let stop = Arc::new(AtomicBool::new(false));
        let next = Arc::new(AtomicUsize::new(0));
        let files = Arc::new(files);
        let (tx, rx) = channel();
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .clamp(1, 4)
            .min(total.max(1));
        for _ in 0..threads {
            let (files, next, stop, tx, ctx) = (
                files.clone(),
                next.clone(),
                stop.clone(),
                tx.clone(),
                ctx.clone(),
            );
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(src) = files.get(i) else { break };
                    let r = convert(src, &r, &out_dir(src, many));
                    if tx.send((src.clone(), r)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Job {
            total,
            saved: Vec::new(),
            failed: Vec::new(),
            stopped: false,
            finished: total == 0,
            stop,
            rx,
        }
    }

    pub fn done(&self) -> usize {
        self.saved.len() + self.failed.len()
    }

    pub fn poll(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok((_, Ok(s))) => self.saved.push(s),
                Ok((src, Err(e))) => self.failed.push((src, e)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.finished = true;
                    break;
                }
            }
        }
        if self.done() >= self.total {
            self.finished = true;
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.stopped = true;
    }

    pub fn before(&self) -> u64 {
        self.saved.iter().map(|s| s.before).sum()
    }

    pub fn after(&self) -> u64 {
        self.saved.iter().map(|s| s.after).sum()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The size before and after, or why the image cannot be converted.
type Sizes = Result<(u64, u64), String>;

/// The new size of one image for the current choices. Runs one encode at a time in the background.
#[derive(Default)]
pub struct Estimate {
    shown: Option<(PathBuf, Recipe)>,
    pub result: Option<Result<(u64, u64), String>>,
    running: Option<(PathBuf, Recipe)>,
    slot: Arc<Mutex<Option<Sizes>>>,
}

impl Estimate {
    /// Returns the result for exactly `src` and `r`, or None while it is being worked out.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        src: &Path,
        r: Recipe,
    ) -> Option<&Result<(u64, u64), String>> {
        let want = (src.to_path_buf(), r);
        if self.running.is_some()
            && let Some(res) = self.slot.lock().ok().and_then(|mut s| s.take())
        {
            self.shown = self.running.take();
            self.result = Some(res);
        }
        if self.running.is_none() && self.shown.as_ref() != Some(&want) {
            self.running = Some(want.clone());
            let slot = self.slot.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let before = std::fs::metadata(&want.0).map(|m| m.len()).unwrap_or(0);
                let res = encode(&want.0, &want.1).map(|(b, _)| (before, b.len() as u64));
                if let Ok(mut s) = slot.lock() {
                    *s = Some(res);
                }
                ctx.request_repaint();
            });
        }
        if self.shown.as_ref() == Some(&(src.to_path_buf(), r)) {
            self.result.as_ref()
        } else {
            None
        }
    }
}

/// The open optimize dialog.
#[derive(Default)]
pub struct Dialog {
    /// Images from `--export`. None means the shown image or its whole folder.
    pub files: Option<Vec<PathBuf>>,
    /// Converts every image of the folder, not only the shown one.
    pub all: bool,
    pub job: Option<Job>,
    pub estimate: Estimate,
}

/// "−84 %" or "+3 %": how much the size changed.
pub fn change(before: u64, after: u64) -> String {
    if before == 0 {
        return String::new();
    }
    let pct = (after as f64 / before as f64 - 1.0) * 100.0;
    if pct < 0.0 {
        format!("\u{2212}{:.0} %", -pct)
    } else {
        format!("+{pct:.0} %")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pinhole-export-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn photo(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let img = RgbImage::from_fn(w, h, |x, y| {
            Rgb([(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8])
        });
        let p = dir.join(name);
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn keep_maps_types() {
        assert_eq!(Format::Keep.resolve(Path::new("a.JPG")), Format::Jpeg);
        assert_eq!(Format::Keep.resolve(Path::new("a.webp")), Format::Webp);
        assert_eq!(Format::Keep.resolve(Path::new("a.bmp")), Format::Png);
        assert_eq!(Format::Webp.resolve(Path::new("a.png")), Format::Webp);
        assert_eq!(Format::from_key("jpg"), Some(Format::Jpeg));
    }

    #[test]
    fn encodes_each_type() {
        let dir = tmp("types");
        let src = photo(&dir, "a.png", 64, 48);
        for (f, magic) in [
            (Format::Jpeg, &b"\xff\xd8"[..]),
            (Format::Webp, b"RIFF"),
            (Format::Png, b"\x89PNG"),
        ] {
            let (bytes, got) = encode(
                &src,
                &Recipe {
                    format: f,
                    quality: 80,
                    max_side: 0,
                },
            )
            .unwrap();
            assert_eq!(got, f);
            assert!(bytes.starts_with(magic), "{f:?}");
            let back = image::load_from_memory(&bytes).unwrap();
            assert_eq!(back.dimensions(), (64, 48));
        }
    }

    #[test]
    fn shrinks_the_longest_side_and_never_grows() {
        let dir = tmp("shrink");
        let src = photo(&dir, "a.png", 400, 200);
        let r = Recipe {
            format: Format::Png,
            quality: 80,
            max_side: 100,
        };
        let (bytes, _) = encode(&src, &r).unwrap();
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().dimensions(),
            (100, 50)
        );
        let r = Recipe {
            max_side: 1000,
            ..r
        };
        let (bytes, _) = encode(&src, &r).unwrap();
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().dimensions(),
            (400, 200)
        );
    }

    #[test]
    fn jpeg_turns_transparent_parts_white() {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 0])));
        assert!(flatten(&img).iter().all(|v| *v == 255));
    }

    #[test]
    fn never_replaces_a_file() {
        let dir = tmp("names");
        let src = photo(&dir, "a.png", 8, 8);
        let r = Recipe {
            format: Format::Png,
            quality: 80,
            max_side: 0,
        };
        let one = convert(&src, &r, &dir).unwrap();
        let two = convert(&src, &r, &dir).unwrap();
        assert_eq!(one.path, dir.join("a-optimized.png"));
        assert_eq!(two.path, dir.join("a-optimized-2.png"));
        assert!(src.exists());
        let webp = convert(
            &src,
            &Recipe {
                format: Format::Webp,
                ..r
            },
            &dir,
        )
        .unwrap();
        assert_eq!(webp.path, dir.join("a.webp"));
    }

    #[test]
    fn many_go_to_a_subfolder() {
        assert_eq!(
            out_dir(Path::new("/p/a.jpg"), true),
            Path::new("/p/Optimized")
        );
        assert_eq!(out_dir(Path::new("/p/a.jpg"), false), Path::new("/p"));
    }

    #[test]
    fn change_reads_well() {
        assert_eq!(change(1000, 160), "\u{2212}84 %");
        assert_eq!(change(100, 103), "+3 %");
    }
}
