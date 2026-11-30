//! Loads full images on worker threads. Holds only the shown image and its neighbours.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use eframe::egui::{self, ColorImage, TextureFilter, TextureHandle, TextureOptions};
use image::{AnimationDecoder, DynamicImage, ImageDecoder};

use crate::info::Info;

/// Animations above this many decoded bytes show their first frame only.
const MAX_ANIMATION_BYTES: usize = 512 << 20;

pub struct Frame {
    pub tex: TextureHandle,
    pub delay: Duration,
}

pub struct Picture {
    pub frames: Vec<Frame>,
    pub info: Info,
    /// True when the texture is smaller than the file, because the GPU limits texture sizes.
    pub scaled: bool,
}

impl Picture {
    /// The frame to show `elapsed` after the animation started.
    pub fn frame_at(&self, elapsed: Duration) -> (&Frame, Option<Duration>) {
        if self.frames.len() < 2 {
            return (&self.frames[0], None);
        }
        let total: Duration = self.frames.iter().map(|f| f.delay).sum();
        let mut t = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos().max(1)) as u64);
        for f in &self.frames {
            if t < f.delay {
                return (f, Some(f.delay - t));
            }
            t -= f.delay;
        }
        (&self.frames[0], Some(self.frames[0].delay))
    }
}

struct Decoded {
    frames: Vec<(ColorImage, Duration)>,
    info: Info,
    scaled: bool,
}

enum Slot {
    Loading,
    Ready(Picture),
    Failed(String),
}

struct Queue {
    jobs: Mutex<VecDeque<(PathBuf, usize)>>,
    ready: Condvar,
}

pub struct Loader {
    slots: HashMap<PathBuf, Slot>,
    queue: Arc<Queue>,
    done: Receiver<(PathBuf, Result<Decoded, String>)>,
}

impl Loader {
    pub fn new(ctx: &egui::Context) -> Loader {
        let queue = Arc::new(Queue {
            jobs: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
        });
        let (tx, done) = channel();
        for _ in 0..2 {
            let queue = queue.clone();
            let tx: Sender<_> = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || work(&queue, &tx, &ctx));
        }
        Loader {
            slots: HashMap::new(),
            queue,
            done,
        }
    }

    /// Moves finished images to the GPU. Drops results for images that are no longer wanted.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, r)) = self.done.try_recv() {
            if !self.slots.contains_key(&path) {
                continue;
            }
            let slot = match r {
                Ok(d) => Slot::Ready(upload(ctx, &path, d)),
                Err(e) => Slot::Failed(e),
            };
            self.slots.insert(path, slot);
        }
    }

    /// Keeps `paths` and frees the rest. The first path loads first.
    pub fn want(&mut self, ctx: &egui::Context, paths: &[PathBuf]) {
        let keep: HashSet<&PathBuf> = paths.iter().collect();
        self.slots.retain(|p, _| keep.contains(p));
        let max_side = ctx.input(|i| i.max_texture_side);
        let Ok(mut jobs) = self.queue.jobs.lock() else {
            return;
        };
        jobs.retain(|(p, _)| keep.contains(p));
        for (i, p) in paths.iter().enumerate() {
            if self.slots.contains_key(p) {
                continue;
            }
            self.slots.insert(p.clone(), Slot::Loading);
            if i == 0 {
                jobs.push_front((p.clone(), max_side));
            } else {
                jobs.push_back((p.clone(), max_side));
            }
            self.queue.ready.notify_one();
        }
    }

    pub fn get(&self, path: &Path) -> Option<&Picture> {
        match self.slots.get(path) {
            Some(Slot::Ready(p)) => Some(p),
            _ => None,
        }
    }

    pub fn error(&self, path: &Path) -> Option<&str> {
        match self.slots.get(path) {
            Some(Slot::Failed(e)) => Some(e),
            _ => None,
        }
    }

    /// Forgets one image, so a changed file loads again.
    pub fn forget(&mut self, path: &Path) {
        self.slots.remove(path);
    }
}

fn upload(ctx: &egui::Context, path: &Path, d: Decoded) -> Picture {
    // Mipmaps keep large photos smooth when they are shown small.
    let opts = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    let frames = d
        .frames
        .into_iter()
        .enumerate()
        .map(|(i, (img, delay))| Frame {
            tex: ctx.load_texture(format!("{}#{i}", path.display()), img, opts),
            delay,
        })
        .collect();
    Picture {
        frames,
        info: d.info,
        scaled: d.scaled,
    }
}

fn work(queue: &Queue, tx: &Sender<(PathBuf, Result<Decoded, String>)>, ctx: &egui::Context) {
    loop {
        let (path, max_side) = {
            let Ok(mut jobs) = queue.jobs.lock() else {
                return;
            };
            loop {
                if let Some(j) = jobs.pop_front() {
                    break j;
                }
                let Ok(j) = queue.ready.wait(jobs) else {
                    return;
                };
                jobs = j;
            }
        };
        let r = decode(&path, max_side as u32);
        if tx.send((path, r)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn decode(path: &Path, max_side: u32) -> Result<Decoded, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let format = reader.format();
    let mut info = Info::read(path, format);
    if let Some(frames) = animation(path, format) {
        let (w, h) = frames
            .first()
            .map_or((0, 0), |(img, _)| (img.size[0] as u32, img.size[1] as u32));
        info.width = w;
        info.height = h;
        info.frames = frames.len();
        return Ok(Decoded {
            frames,
            info,
            scaled: false,
        });
    }
    let mut img = upright(path)?;
    info.width = img.width();
    info.height = img.height();
    info.frames = 1;
    let scaled = img.width() > max_side || img.height() > max_side;
    if scaled {
        img = img.resize(max_side, max_side, image::imageops::FilterType::Triangle);
    }
    Ok(Decoded {
        frames: vec![(to_color(img), Duration::ZERO)],
        info,
        scaled,
    })
}

/// The first frame with the EXIF orientation applied, so phone photos stand up.
pub fn upright(path: &Path) -> Result<DynamicImage, String> {
    let mut dec = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let orientation = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(img)
}

/// All frames of an animated GIF or WebP. None for still images and for very long animations.
fn animation(
    path: &Path,
    format: Option<image::ImageFormat>,
) -> Option<Vec<(ColorImage, Duration)>> {
    let file = || std::fs::File::open(path).ok().map(BufReader::new);
    let frames = match format? {
        image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(file()?)
            .ok()?
            .into_frames(),
        image::ImageFormat::WebP => {
            let d = image::codecs::webp::WebPDecoder::new(file()?).ok()?;
            if !d.has_animation() {
                return None;
            }
            d.into_frames()
        }
        _ => return None,
    };
    let mut out = Vec::new();
    let mut bytes = 0;
    for f in frames {
        let f = f.ok()?;
        let (n, d) = f.delay().numer_denom_ms();
        // Browsers show frames under 20 ms for 100 ms. Old GIFs depend on it.
        let ms = n.checked_div(d).unwrap_or(100);
        let ms = if ms < 20 { 100 } else { ms };
        let buf = f.into_buffer();
        bytes += buf.as_raw().len();
        if bytes > MAX_ANIMATION_BYTES {
            out.truncate(1);
            break;
        }
        let size = [buf.width() as usize, buf.height() as usize];
        out.push((
            ColorImage::from_rgba_unmultiplied(size, buf.as_raw()),
            Duration::from_millis(ms as u64),
        ));
    }
    // One frame is a still image. The normal path reads its orientation.
    (out.len() > 1).then_some(out)
}

pub fn to_color(img: DynamicImage) -> ColorImage {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}
