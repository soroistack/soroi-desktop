//! Small copies for the filmstrip and the grid, made on worker threads and cached on disk.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder};

use crate::picture::to_color;

/// Sharp in a grid cell on a 2x screen.
const SIDE: u32 = 384;
/// Jobs past this count are dropped. The strip asks again when they scroll into view.
const MAX_JOBS: usize = 96;

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Queue {
    jobs: Mutex<VecDeque<PathBuf>>,
    ready: Condvar,
}

pub struct Thumbs {
    slots: HashMap<PathBuf, Slot>,
    queue: Arc<Queue>,
    done: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Thumbs {
        let queue = Arc::new(Queue {
            jobs: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
        });
        let (tx, done) = channel();
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 4));
        for _ in 0..workers {
            let queue = queue.clone();
            let tx: Sender<_> = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || work(&queue, &tx, &ctx));
        }
        Thumbs {
            slots: HashMap::new(),
            queue,
            done,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, img)) = self.done.try_recv() {
            let slot = match img {
                Some(img) => Slot::Ready(ctx.load_texture(
                    format!("thumb:{}", path.display()),
                    img,
                    TextureOptions::LINEAR,
                )),
                None => Slot::Failed,
            };
            self.slots.insert(path, slot);
        }
    }

    /// The texture when it is ready. The first call starts the load.
    pub fn get(&mut self, path: &Path) -> Option<TextureHandle> {
        match self.slots.get(path) {
            Some(Slot::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        self.slots.insert(path.to_path_buf(), Slot::Loading);
        if let Ok(mut jobs) = self.queue.jobs.lock() {
            jobs.push_front(path.to_path_buf());
            while jobs.len() > MAX_JOBS {
                if let Some(old) = jobs.pop_back() {
                    self.slots.remove(&old);
                }
            }
        }
        self.queue.ready.notify_one();
        None
    }

    pub fn failed(&self, path: &Path) -> bool {
        matches!(self.slots.get(path), Some(Slot::Failed))
    }

    pub fn forget(&mut self, path: &Path) {
        self.slots.remove(path);
    }
}

fn work(queue: &Queue, tx: &Sender<(PathBuf, Option<ColorImage>)>, ctx: &egui::Context) {
    loop {
        let path = {
            let Ok(mut jobs) = queue.jobs.lock() else {
                return;
            };
            loop {
                if let Some(p) = jobs.pop_front() {
                    break p;
                }
                let Ok(j) = queue.ready.wait(jobs) else {
                    return;
                };
                jobs = j;
            }
        };
        let img = load(&path);
        if tx.send((path, img)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(path: &Path) -> Option<ColorImage> {
    let cached = cache_path(path);
    if let Some(c) = &cached
        && let Ok(img) = image::open(c)
    {
        return Some(to_color(img));
    }
    let mut dec = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let orientation = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let small = img.thumbnail(SIDE, SIDE);
    if let Some(c) = cached {
        let _ = c.parent().map(std::fs::create_dir_all);
        let _ = small.to_rgba8().save(&c);
    }
    Some(to_color(small))
}

/// The cache file changes when the image's path, size or time changes, or the thumbnail size.
fn cache_path(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    SIDE.hash(&mut h);
    Some(
        dirs::cache_dir()?
            .join("pinhole")
            .join("thumbs")
            .join(format!("{:016x}.png", h.finish())),
    )
}
