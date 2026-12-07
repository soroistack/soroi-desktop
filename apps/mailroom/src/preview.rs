//! Shows the HTML part the way a mail client shows it. egui cannot draw HTML, so Blitz lays
//! out the page and paints it to pixels on a worker thread. The window shows the pixels.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyrender::{AntiAliasing, PaintScene as _, render_to_buffer};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, CursorIcon, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2,
};

/// Taller pages are cut. A long newsletter is about 6000 px.
const MAX_HEIGHT: f32 = 30_000.0;
/// Rows per texture. GPUs refuse textures over 8192 px.
const TILE: u32 = 4096;
/// The wait for remote images before the page shows without them.
const IMAGE_WAIT: Duration = Duration::from_secs(8);
/// Space around the page, like the reading pane of a mail app. It takes the page's background.
const PAD: f32 = 16.0;

enum Job {
    Paint { width: u32, scale: f32 },
    Hit { x: f32, y: f32, reply: Sender<Option<String>> },
}

struct Frame {
    key: (u32, u32),
    width: u32,
    height: u32,
    scale: f32,
    rgba: Vec<u8>,
}

/// The preview of one mail. It lives while that mail is open.
pub struct Preview {
    pub id: String,
    jobs: Sender<Job>,
    frames: Receiver<Frame>,
    asked: Option<(u32, u32)>,
    shown: Option<Shown>,
    pointer: Option<(f32, f32)>,
    link: Option<String>,
}

struct Shown {
    key: (u32, u32),
    background: Color32,
    size: egui::Vec2,
    tiles: Vec<(TextureHandle, Rect)>,
}

impl Preview {
    pub fn new(ctx: &egui::Context, id: &str, html: String) -> Preview {
        let (jobs, job_rx) = mpsc::channel();
        let (frame_tx, frames) = mpsc::channel();
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("preview".into())
            .spawn(move || worker(ctx, html, job_rx, frame_tx))
            .expect("spawn preview thread");
        Preview { id: id.to_string(), jobs, frames, asked: None, shown: None, pointer: None, link: None }
    }

    /// Draws the page at the given width. Returns the link the user clicked.
    pub fn show(&mut self, ui: &mut Ui, width: f32) -> Option<String> {
        let scale = ui.ctx().pixels_per_point();
        let key = ((width - 2.0 * PAD).floor().max(200.0) as u32, (scale * 100.0).round() as u32);
        if self.asked != Some(key) {
            self.asked = Some(key);
            let _ = self.jobs.send(Job::Paint { width: key.0, scale });
        }
        while let Ok(f) = self.frames.try_recv() {
            self.shown = Some(upload(ui.ctx(), &self.id, f));
            self.pointer = None;
        }
        let Some(s) = &self.shown else {
            let (r, _) = ui.allocate_exact_size(vec2(width, 120.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(8), Color32::WHITE);
            return None;
        };
        let (outer, resp) = ui.allocate_exact_size(s.size + vec2(2.0 * PAD, 2.0 * PAD), Sense::click());
        let r = outer.shrink(PAD);
        let p = ui.painter();
        p.rect_filled(outer, CornerRadius::same(8), s.background);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (tex, at) in &s.tiles {
            p.image(tex.id(), at.translate(r.min.to_vec2()), uv, Color32::WHITE);
        }
        let stale = s.key != key;
        match resp.hover_pos() {
            Some(at) if !stale && r.contains(at) => {
                let local = ((at.x - r.min.x).round(), (at.y - r.min.y).round());
                if self.pointer != Some(local) {
                    self.pointer = Some(local);
                    self.link = self.hit(local.0, local.1);
                }
            }
            _ => {
                self.pointer = None;
                self.link = None;
            }
        }
        let link = self.link.clone()?;
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&link);
        resp.clicked().then_some(link)
    }

    /// Asks the worker which link is under the pointer. A busy worker answers nothing.
    fn hit(&self, x: f32, y: f32) -> Option<String> {
        let (reply, rx) = mpsc::channel();
        self.jobs.send(Job::Hit { x, y, reply }).ok()?;
        rx.recv_timeout(Duration::from_millis(15)).ok().flatten()
    }
}

fn upload(ctx: &egui::Context, id: &str, f: Frame) -> Shown {
    let row = f.width as usize * 4;
    let mut tiles = Vec::new();
    let mut y = 0;
    while y < f.height {
        let h = TILE.min(f.height - y);
        let bytes = &f.rgba[y as usize * row..(y + h) as usize * row];
        let img = ColorImage::from_rgba_premultiplied([f.width as usize, h as usize], bytes);
        let tex = ctx.load_texture(format!("preview-{id}-{y}"), img, TextureOptions::LINEAR);
        let at = Rect::from_min_size(pos2(0.0, y as f32 / f.scale), vec2(f.width as f32 / f.scale, h as f32 / f.scale));
        tiles.push((tex, at));
        y += h;
    }
    let background = match f.rgba.get(..4) {
        Some(&[r, g, b, _]) => Color32::from_rgb(r, g, b),
        _ => Color32::WHITE,
    };
    Shown { key: f.key, background, size: vec2(f.width as f32 / f.scale, f.height as f32 / f.scale), tiles }
}

fn worker(ctx: egui::Context, html: String, jobs: Receiver<Job>, frames: Sender<Frame>) {
    let net = Arc::new(Net::default());
    let mut doc: Option<HtmlDocument> = None;
    let mut key = (0, 0);
    // Set while remote images load. The page shows again once they are in or time runs out.
    let mut waiting: Option<Instant> = None;
    loop {
        let job = match waiting {
            Some(_) => match jobs.recv_timeout(Duration::from_millis(20)) {
                Ok(j) => Some(j),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match jobs.recv() {
                Ok(j) => Some(j),
                Err(_) => return,
            },
        };
        match job {
            Some(Job::Hit { x, y, reply }) => {
                let _ = reply.send(doc.as_ref().and_then(|d| link_at(d, x, y)));
            }
            Some(Job::Paint { mut width, mut scale }) => {
                // Only the newest size matters while the user drags the window edge.
                while let Ok(next) = jobs.try_recv() {
                    match next {
                        Job::Paint { width: w, scale: s } => (width, scale) = (w, s),
                        Job::Hit { reply, .. } => drop(reply),
                    }
                }
                key = (width, (scale * 100.0).round() as u32);
                let mut d = HtmlDocument::from_html(
                    &html,
                    DocumentConfig {
                        net_provider: Some(net.clone() as _),
                        viewport: Some(Viewport::new(
                            (width as f32 * scale) as u32,
                            (800.0 * scale) as u32,
                            scale,
                            ColorScheme::Light,
                        )),
                        // Incremental layout misses the rows and cells that tables.rs adds.
                        incremental: Some(false),
                        ..Default::default()
                    },
                );
                d.resolve(0.0);
                if crate::tables::wrap_stray_parts(&mut d) {
                    d.resolve(0.0);
                }
                if frames.send(paint(&mut d, key)).is_err() {
                    return;
                }
                ctx.request_repaint();
                waiting = (net.pending.load(Ordering::SeqCst) > 0).then(|| Instant::now() + IMAGE_WAIT);
                doc = Some(d);
            }
            None => {}
        }
        if let (Some(end), Some(d)) = (waiting, doc.as_mut())
            && (net.pending.load(Ordering::SeqCst) == 0 || Instant::now() > end)
        {
            waiting = None;
            d.resolve(0.0);
            if frames.send(paint(d, key)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }
}

fn paint(d: &mut HtmlDocument, key: (u32, u32)) -> Frame {
    let (width, scale) = (key.0, key.1 as f32 / 100.0);
    let h = d.root_element().final_layout().size.height.clamp(40.0, MAX_HEIGHT);
    let (pw, ph) = ((width as f32 * scale) as u32, (h * scale).ceil() as u32);
    let rgba = render_to_buffer::<VelloCpuImageRenderer, _>(
        |s| {
            let all = peniko::kurbo::Rect::new(0.0, 0.0, pw as f64, ph as f64);
            s.fill(peniko::Fill::NonZero, Default::default(), peniko::Color::WHITE, None, &all, AntiAliasing::Enabled);
            blitz_paint::paint_scene(s, d, scale as f64, pw, ph, 0, 0);
        },
        pw,
        ph,
    );
    Frame { key, width: pw, height: ph, scale, rgba }
}

/// The `href` of the link at a point, in CSS pixels from the top left of the page.
fn link_at(d: &HtmlDocument, x: f32, y: f32) -> Option<String> {
    let mut id = Some(d.hit(x, y)?.node_id);
    while let Some(n) = id.and_then(|i| d.get_node(i)) {
        if n.data.is_element_with_tag_name(&blitz_dom::local_name!("a")) {
            return n.attr(blitz_dom::local_name!("href")).map(str::to_string).filter(|h| !h.starts_with('#'));
        }
        id = n.parent;
    }
    None
}

/// Loads images and style sheets for the page. It keeps what it loaded, so a new size
/// paints without loading again. It reads data: URLs and fetches http and https.
#[derive(Default)]
struct Net {
    cache: Arc<Mutex<HashMap<String, Bytes>>>,
    pending: Arc<AtomicUsize>,
}

impl NetProvider for Net {
    fn fetch(&self, _doc: usize, req: Request, handler: Box<dyn NetHandler>) {
        let url = req.url.to_string();
        if req.url.scheme() == "data" {
            match data_url::DataUrl::process(&url).ok().and_then(|d| d.decode_to_vec().ok()) {
                Some((b, _)) => handler.bytes(url, b.into()),
                None => handler.error(url, "bad data URL".into()),
            }
            return;
        }
        if let Some(b) = self.cache.lock().unwrap().get(&url).cloned() {
            handler.bytes(url, b);
            return;
        }
        if !matches!(req.url.scheme(), "http" | "https") {
            handler.error(url, "only http and https".into());
            return;
        }
        self.pending.fetch_add(1, Ordering::SeqCst);
        let pending = self.pending.clone();
        let cache = self.cache.clone();
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(IMAGE_WAIT)).build().into();
        thread::spawn(move || {
            match agent.get(&url).call().and_then(|mut r| r.body_mut().read_to_vec()) {
                Ok(b) => {
                    let b = Bytes::from(b);
                    cache.lock().unwrap().insert(url.clone(), b.clone());
                    handler.bytes(url, b);
                }
                Err(e) => handler.error(url, e.to_string()),
            }
            pending.fetch_sub(1, Ordering::SeqCst);
        });
    }
}
