//! Covers. They stay in memory only, and the oldest go first: Spotify's terms allow no lasting copies.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};

use crate::{api, demo};

const KEEP: usize = 300;
const THREADS: usize = 3;

pub struct Covers {
    /// None while a cover loads, and for good when it failed.
    slots: HashMap<String, Option<TextureHandle>>,
    order: VecDeque<String>,
    jobs: Sender<String>,
    done: Receiver<(String, ColorImage)>,
}

fn load(agent: &ureq::Agent, url: &str) -> Option<ColorImage> {
    if let Some(cover) = url.strip_prefix("demo:") {
        return demo::cover(cover);
    }
    if !url.starts_with("https://") {
        return None;
    }
    let bytes = agent.get(url).call().ok()?.body_mut().read_to_vec().ok()?;
    let img = image::load_from_memory(&bytes).ok()?.into_rgb8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::new(size, img.pixels().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect()))
}

impl Covers {
    pub fn new(ctx: &Context) -> Covers {
        let (jobs, rx) = channel::<String>();
        let (tx, done) = channel();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..THREADS {
            let (rx, tx, ctx) = (rx.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let agent = api::agent();
                loop {
                    let job = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(url) = job else { return };
                    if let Some(img) = load(&agent, &url) {
                        let _ = tx.send((url, img));
                        ctx.request_repaint();
                    }
                }
            });
        }
        Covers { slots: HashMap::new(), order: VecDeque::new(), jobs, done }
    }

    /// Takes the covers that finished loading. Call it once per frame.
    pub fn take(&mut self, ctx: &Context) {
        for (url, img) in self.done.try_iter() {
            if let Some(slot) = self.slots.get_mut(&url) {
                *slot = Some(ctx.load_texture(url, img, TextureOptions::LINEAR));
            }
        }
    }

    /// The cover, once it has loaded. The first call starts the download.
    pub fn get(&mut self, url: &str) -> Option<TextureId> {
        if url.is_empty() {
            return None;
        }
        if let Some(slot) = self.slots.get(url) {
            return slot.as_ref().map(TextureHandle::id);
        }
        if self.order.len() >= KEEP
            && let Some(old) = self.order.pop_front()
        {
            self.slots.remove(&old);
        }
        self.slots.insert(url.into(), None);
        self.order.push_back(url.into());
        let _ = self.jobs.send(url.into());
        None
    }
}
