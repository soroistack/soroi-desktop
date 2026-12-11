//! Preview pictures for the seek bar. ffmpeg grabs the keyframe nearest each spot on a worker
//! thread. Only the newest wish is kept, so sweeping over the bar never builds a queue.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

pub const WIDTH: u32 = 320;
/// Previews per file. More look the same on a seek bar and cost more ffmpeg runs.
const SLOTS: f64 = 150.0;

struct Job {
    source: String,
    slot: u32,
    at: f64,
    height: u32,
}

#[derive(Default)]
struct Wish {
    job: Option<Job>,
}

pub struct Thumbs {
    source: String,
    textures: HashMap<u32, TextureHandle>,
    asked: Option<u32>,
    wish: Arc<(Mutex<Wish>, Condvar)>,
    rx: Receiver<(String, u32, Option<ColorImage>)>,
    /// ffmpeg is missing or failed on this file.
    broken: bool,
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Thumbs {
        let wish: Arc<(Mutex<Wish>, Condvar)> = Default::default();
        let (tx, rx) = channel();
        let w = wish.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new().name("thumbs".into()).spawn(move || worker(w, tx, ctx)).ok();
        Thumbs { source: String::new(), textures: HashMap::new(), asked: None, wish, rx, broken: false }
    }

    fn slot(dur: f64, at: f64) -> (u32, f64) {
        let step = (dur / SLOTS).max(2.0);
        let slot = (at / step).floor().max(0.0) as u32;
        (slot, (slot as f64 + 0.5) * step)
    }

    /// The preview for `at` seconds into `source`, or the nearest one made so far while it loads.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        source: &str,
        dur: f64,
        size: (i64, i64),
        at: f64,
    ) -> Option<TextureHandle> {
        if crate::fmt::is_url(source) || dur <= 0.0 || size.0 <= 0 {
            return None;
        }
        if self.source != source {
            self.source = source.to_string();
            self.textures.clear();
            self.asked = None;
            self.broken = false;
        }
        while let Ok((src, slot, img)) = self.rx.try_recv() {
            match img {
                Some(img) if src == self.source => {
                    let tex = ctx.load_texture(format!("thumb-{slot}"), img, TextureOptions::LINEAR);
                    self.textures.insert(slot, tex);
                }
                None if src == self.source => self.broken = true,
                _ => {}
            }
        }
        if self.broken {
            return None;
        }
        let (slot, mid) = Thumbs::slot(dur, at);
        if !self.textures.contains_key(&slot) && self.asked != Some(slot) {
            self.asked = Some(slot);
            let height = ((WIDTH as f64 * size.1 as f64 / size.0 as f64 / 2.0).round() * 2.0).max(2.0) as u32;
            let (lock, cv) = &*self.wish;
            if let Ok(mut w) = lock.lock() {
                w.job = Some(Job { source: source.to_string(), slot, at: mid.min(dur - 0.5).max(0.0), height });
                cv.notify_one();
            }
        }
        self.textures
            .get(&slot)
            .cloned()
            .or_else(|| self.textures.iter().min_by_key(|(s, _)| s.abs_diff(slot)).map(|(_, t)| t.clone()))
    }
}

fn worker(wish: Arc<(Mutex<Wish>, Condvar)>, tx: Sender<(String, u32, Option<ColorImage>)>, ctx: egui::Context) {
    let (lock, cv) = &*wish;
    loop {
        let job = {
            let Ok(mut w) = lock.lock() else { return };
            loop {
                if let Some(j) = w.job.take() {
                    break j;
                }
                w = match cv.wait(w) {
                    Ok(w) => w,
                    Err(_) => return,
                };
            }
        };
        let img = grab(&job.source, job.at, job.height);
        if tx.send((job.source, job.slot, img)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn grab(source: &str, at: f64, height: u32) -> Option<ColorImage> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &format!("{at:.2}"), "-i", source, "-frames:v", "1"])
        .args(["-vf", &format!("scale={WIDTH}:{height}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let need = (WIDTH * height * 4) as usize;
    (out.status.success() && out.stdout.len() >= need)
        .then(|| ColorImage::from_rgba_unmultiplied([WIDTH as usize, height as usize], &out.stdout[..need]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_cover_the_file() {
        assert_eq!(Thumbs::slot(3000.0, 0.0), (0, 10.0));
        assert_eq!(Thumbs::slot(3000.0, 25.0), (1, 30.0));
        // Short clips keep two seconds per slot.
        assert_eq!(Thumbs::slot(60.0, 5.0), (2, 5.0));
    }
}
