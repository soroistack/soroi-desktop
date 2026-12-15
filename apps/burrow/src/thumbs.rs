//! Small images and the first lines of text files for the grid view. They load on worker threads.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder};

use crate::fs::Entry;
use crate::preview::{self, What};

/// Sharp in a grid cell on a 2x screen.
const SIDE: u32 = 320;
/// Jobs past this count are dropped. The grid asks again when they scroll into view.
const MAX_JOBS: usize = 96;
/// The cache starts over past this count, so long browsing does not keep every texture.
const MAX_SLOTS: usize = 1500;
const TEXT_BYTES: u64 = 4 << 10;
const TEXT_LINES: usize = 16;
const LINE_CHARS: usize = 80;

pub enum Thumb {
    Image(TextureHandle),
    Text(Vec<String>),
}

enum Slot {
    Loading,
    Ready(Thumb),
    Failed,
}

enum Loaded {
    Image(ColorImage),
    Text(Vec<String>),
}

type Key = (PathBuf, i64);

struct Queue {
    jobs: Mutex<VecDeque<(Key, What)>>,
    ready: Condvar,
}

pub struct Thumbs {
    slots: HashMap<Key, Slot>,
    queue: Arc<Queue>,
    done: Receiver<(Key, Option<Loaded>)>,
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Thumbs {
        let queue = Arc::new(Queue { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new() });
        let (tx, done) = channel();
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 4));
        for _ in 0..workers {
            let (queue, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || work(&queue, &tx, &ctx));
        }
        Thumbs { slots: HashMap::new(), queue, done }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, loaded)) = self.done.try_recv() {
            let slot = match loaded {
                Some(Loaded::Image(img)) => Slot::Ready(Thumb::Image(ctx.load_texture(format!("thumb:{}", key.0.display()), img, TextureOptions::LINEAR))),
                Some(Loaded::Text(lines)) => Slot::Ready(Thumb::Text(lines)),
                None => Slot::Failed,
            };
            // A dropped job has no slot any more, so its late answer is not kept.
            if let Some(s) = self.slots.get_mut(&key) {
                *s = slot;
            }
        }
    }

    /// The thumbnail when it is ready. The first call starts the load. Folders and other files get none.
    pub fn get(&mut self, e: &Entry) -> Option<&Thumb> {
        let what = preview::kind_of(e);
        if !matches!(what, What::Image | What::Text) {
            return None;
        }
        let key = (e.path.clone(), e.modified);
        if !self.slots.contains_key(&key) {
            if self.slots.len() > MAX_SLOTS {
                self.slots.clear();
            }
            self.slots.insert(key.clone(), Slot::Loading);
            if let Ok(mut jobs) = self.queue.jobs.lock() {
                jobs.push_front((key.clone(), what));
                while jobs.len() > MAX_JOBS {
                    if let Some((old, _)) = jobs.pop_back() {
                        self.slots.remove(&old);
                    }
                }
            }
            self.queue.ready.notify_one();
        }
        match self.slots.get(&key) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }
}

fn work(queue: &Queue, tx: &Sender<(Key, Option<Loaded>)>, ctx: &egui::Context) {
    loop {
        let (key, what) = {
            let Ok(mut jobs) = queue.jobs.lock() else { return };
            loop {
                if let Some(j) = jobs.pop_front() {
                    break j;
                }
                let Ok(j) = queue.ready.wait(jobs) else { return };
                jobs = j;
            }
        };
        let loaded = if what == What::Image { image(&key.0) } else { text(&key.0) };
        if tx.send((key, loaded)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn image(path: &Path) -> Option<Loaded> {
    let mut dec = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let rgba = img.thumbnail(SIDE, SIDE).to_rgba8();
    Some(Loaded::Image(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())))
}

/// The first lines of a text file. A NUL byte means a binary file, which gets no thumbnail.
fn text(path: &Path) -> Option<Loaded> {
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(TEXT_BYTES).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let s = String::from_utf8_lossy(&buf);
    Some(Loaded::Text(s.lines().take(TEXT_LINES).map(|l| l.replace('\t', "    ").chars().take(LINE_CHARS).collect()).collect()))
}
