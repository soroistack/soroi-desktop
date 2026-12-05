//! Loads scaled copies of the wallpapers on worker threads. Small ones are cached on disk.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Small,
    Large,
}

impl Size {
    fn width(self) -> u32 {
        match self {
            Size::Small => 400,
            Size::Large => 1600,
        }
    }
}

type Key = (PathBuf, Size);

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Queue {
    jobs: Mutex<VecDeque<Key>>,
    ready: Condvar,
}

pub struct Thumbs {
    slots: HashMap<Key, Slot>,
    queue: Arc<Queue>,
    done: Receiver<(Key, Option<ColorImage>)>,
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

    /// Moves finished images to the GPU. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.done.try_recv() {
            let slot = match img {
                Some(img) => {
                    let name = format!("{}:{:?}", key.0.display(), key.1);
                    Slot::Ready(ctx.load_texture(name, img, TextureOptions::LINEAR))
                }
                None => Slot::Failed,
            };
            self.slots.insert(key, slot);
        }
    }

    /// The texture when it is ready. The first call starts the load. Large images load first.
    pub fn get(&mut self, path: &Path, size: Size) -> Option<TextureHandle> {
        let key = (path.to_path_buf(), size);
        match self.slots.get(&key) {
            Some(Slot::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        self.slots.insert(key.clone(), Slot::Loading);
        if let Ok(mut jobs) = self.queue.jobs.lock() {
            match size {
                Size::Large => jobs.push_front(key),
                Size::Small => jobs.push_back(key),
            }
        }
        self.queue.ready.notify_one();
        None
    }

    /// True when the image could not be read.
    pub fn failed(&self, path: &Path, size: Size) -> bool {
        matches!(
            self.slots.get(&(path.to_path_buf(), size)),
            Some(Slot::Failed)
        )
    }

    /// Drops one image, so it loads again. For a file that was painted after a failed load.
    pub fn forget(&mut self, path: &Path) {
        for size in [Size::Small, Size::Large] {
            self.slots.remove(&(path.to_path_buf(), size));
        }
    }

    /// Drops everything, so changed files load again.
    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

fn work(queue: &Queue, tx: &Sender<(Key, Option<ColorImage>)>, ctx: &egui::Context) {
    loop {
        let key = {
            let Ok(mut jobs) = queue.jobs.lock() else {
                return;
            };
            loop {
                if let Some(k) = jobs.pop_front() {
                    break k;
                }
                let Ok(j) = queue.ready.wait(jobs) else {
                    return;
                };
                jobs = j;
            }
        };
        let img = load(&key.0, key.1);
        if tx.send((key, img)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(path: &Path, size: Size) -> Option<ColorImage> {
    let cached = (size == Size::Small).then(|| cache_path(path)).flatten();
    if let Some(c) = &cached
        && let Ok(img) = image::open(c)
    {
        return Some(to_color(img));
    }
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let w = size.width().min(img.width());
    let h = (img.height() as u64 * w as u64 / img.width().max(1) as u64) as u32;
    let small = img.thumbnail(w, h.max(1));
    if let Some(c) = cached {
        let _ = c.parent().map(std::fs::create_dir_all);
        let _ = small.to_rgb8().save(&c);
    }
    Some(to_color(small))
}

fn to_color(img: image::DynamicImage) -> ColorImage {
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

/// The cache file changes when the image's path, size or time changes.
fn cache_path(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    Some(
        dirs::cache_dir()?
            .join("backdrop")
            .join("thumbs")
            .join(format!("{:016x}.png", h.finish())),
    )
}
