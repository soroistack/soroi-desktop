//! Runs API calls off the UI thread. Page calls go through one worker in order, so saves never
//! overtake each other. Images and uploads get their own short threads.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage};
use serde_json::Value;

use crate::api::{Api, ApiError, Hit, Page, Result, Summary};
use crate::demo::Demo;

#[derive(Clone)]
pub enum Backend {
    Http(Api),
    Demo(Arc<Mutex<Demo>>),
}

impl Backend {
    pub fn base(&self) -> &str {
        match self {
            Backend::Http(api) => &api.base,
            Backend::Demo(_) => crate::account::DEFAULT_SERVER,
        }
    }

    fn demo<T>(d: &Arc<Mutex<Demo>>, f: impl FnOnce(&mut Demo) -> T) -> T {
        f(&mut d.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        match self {
            Backend::Http(api) => api.list(),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.list())),
        }
    }

    pub fn get(&self, id: &str) -> Result<Page> {
        match self {
            Backend::Http(api) => api.get(id),
            Backend::Demo(d) => Backend::demo(d, |d| d.get(id)),
        }
    }

    pub fn create(&self, title: &str) -> Result<Summary> {
        match self {
            Backend::Http(api) => api.create(title),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.create(title))),
        }
    }

    pub fn update(&self, id: &str, title: Option<&str>, doc: Option<&Value>) -> Result<Summary> {
        match self {
            Backend::Http(api) => api.update(id, title, doc),
            Backend::Demo(d) => Backend::demo(d, |d| d.update(id, title, doc)),
        }
    }

    fn remove(&self, id: &str) -> Result<()> {
        match self {
            Backend::Http(api) => api.remove(id),
            Backend::Demo(d) => {
                Backend::demo(d, |d| d.remove(id));
                Ok(())
            }
        }
    }

    fn search(&self, q: &str) -> Result<Vec<Hit>> {
        match self {
            Backend::Http(api) => api.search(q),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.search(q))),
        }
    }

    fn set_shared(&self, id: &str, shared: bool) -> Result<Option<String>> {
        match self {
            Backend::Http(api) => api.set_shared(id, shared),
            Backend::Demo(d) => Backend::demo(d, |d| d.set_shared(id, shared)),
        }
    }

    fn file(&self, src: &str) -> Result<Vec<u8>> {
        match self {
            Backend::Http(api) => api.file(src),
            Backend::Demo(d) => Backend::demo(d, |d| d.file(src)),
        }
    }

    fn upload(&self, bytes: &[u8], mime: &str, name: &str) -> Result<String> {
        match self {
            Backend::Http(api) => api.upload(bytes, mime, name),
            Backend::Demo(_) => Err(ApiError::Server("The demo does not store images.".into())),
        }
    }
}

pub enum Cmd {
    List,
    Get(String),
    Create(String),
    Update {
        id: String,
        title: Option<String>,
        doc: Option<Value>,
        rev: u64,
    },
    Remove(String),
    Search(String, u64),
    Share(String, bool),
}

pub enum Msg {
    Pages(Vec<Summary>),
    Page(Page),
    PageFailed(String, ApiError),
    Created(Summary),
    Saved { id: String, rev: u64, summary: Summary },
    SaveFailed { id: String, error: ApiError },
    Removed(String),
    Hits(u64, Vec<Hit>),
    Shared(String, Option<String>),
    Image(String, std::result::Result<ColorImage, String>),
    Uploaded { url: String, ticket: u64 },
    UploadFailed { ticket: u64, error: String },
    Failed(ApiError),
}

pub struct Worker {
    pub backend: Backend,
    tx: Sender<Cmd>,
    msg_tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    ctx: egui::Context,
}

impl Worker {
    pub fn spawn(backend: Backend, ctx: egui::Context) -> Worker {
        let (tx, cmd_rx) = channel::<Cmd>();
        let (msg_tx, rx) = channel::<Msg>();
        let (b, out, c) = (backend.clone(), msg_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            for cmd in cmd_rx {
                let msg = run(&b, cmd);
                if out.send(msg).is_err() {
                    break;
                }
                c.request_repaint();
            }
        });
        Worker {
            backend,
            tx,
            msg_tx,
            rx,
            ctx,
        }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Loads and decodes an image on its own thread.
    pub fn image(&self, src: &str) {
        let (b, out, ctx, src) = (self.backend.clone(), self.msg_tx.clone(), self.ctx.clone(), src.to_string());
        std::thread::spawn(move || {
            let result = b.file(&src).map_err(|e| e.to_string()).and_then(|bytes| decode(&bytes));
            let _ = out.send(Msg::Image(src, result));
            ctx.request_repaint();
        });
    }

    /// Uploads an image. The ticket matches the answer to the placeholder in the editor.
    pub fn upload(&self, bytes: Vec<u8>, mime: String, name: String, ticket: u64) {
        let (b, out, ctx) = (self.backend.clone(), self.msg_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let msg = match b.upload(&bytes, &mime, &name) {
                Ok(url) => Msg::Uploaded { url, ticket },
                Err(e) => Msg::UploadFailed {
                    ticket,
                    error: e.to_string(),
                },
            };
            let _ = out.send(msg);
            ctx.request_repaint();
        });
    }
}

impl Worker {
    /// Asks for an image file with zenity, then uploads it. Cancel removes the placeholder without a message.
    pub fn pick_and_upload(&self, ticket: u64) {
        let (b, out, ctx) = (self.backend.clone(), self.msg_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let picked = std::process::Command::new("zenity")
                .args([
                    "--file-selection",
                    "--title=Add an image",
                    "--file-filter=Images | *.png *.jpg *.jpeg *.gif *.webp *.avif",
                ])
                .output();
            let msg = match picked {
                Err(_) => Msg::UploadFailed {
                    ticket,
                    error: "Install zenity to pick files, or drop the image on the page.".into(),
                },
                Ok(o) if !o.status.success() => Msg::UploadFailed {
                    ticket,
                    error: String::new(),
                },
                Ok(o) => {
                    let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map_or("image".into(), |n| n.to_string_lossy().to_string());
                    match (image_mime(&name), std::fs::read(&path)) {
                        (Some(mime), Ok(bytes)) => match b.upload(&bytes, mime, &name) {
                            Ok(url) => Msg::Uploaded { url, ticket },
                            Err(e) => Msg::UploadFailed {
                                ticket,
                                error: e.to_string(),
                            },
                        },
                        (None, _) => Msg::UploadFailed {
                            ticket,
                            error: "Only PNG, JPEG, GIF, WebP and AVIF images work.".into(),
                        },
                        (_, Err(e)) => Msg::UploadFailed {
                            ticket,
                            error: e.to_string(),
                        },
                    }
                }
            };
            let _ = out.send(msg);
            ctx.request_repaint();
        });
    }
}

fn run(b: &Backend, cmd: Cmd) -> Msg {
    match cmd {
        Cmd::List => b.list().map_or_else(Msg::Failed, Msg::Pages),
        Cmd::Get(id) => match b.get(&id) {
            Ok(p) => Msg::Page(p),
            Err(e) => Msg::PageFailed(id, e),
        },
        Cmd::Create(title) => b.create(&title).map_or_else(Msg::Failed, Msg::Created),
        Cmd::Update { id, title, doc, rev } => match b.update(&id, title.as_deref(), doc.as_ref()) {
            Ok(summary) => Msg::Saved { id, rev, summary },
            Err(error) => Msg::SaveFailed { id, error },
        },
        Cmd::Remove(id) => b.remove(&id).map_or_else(Msg::Failed, |()| Msg::Removed(id)),
        Cmd::Search(q, seq) => b.search(&q).map_or_else(Msg::Failed, |hits| Msg::Hits(seq, hits)),
        Cmd::Share(id, on) => b.set_shared(&id, on).map_or_else(Msg::Failed, |s| Msg::Shared(id, s)),
    }
}

/// Decodes PNG, JPEG, GIF or WebP. Big images shrink to 1800 px wide, enough for the editor.
pub fn decode(bytes: &[u8]) -> std::result::Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "This image format does not show here.".to_string())?;
    let img = if img.width() > 1800 {
        img.thumbnail(1800, 1800 * img.height() / img.width().max(1))
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// The MIME type for an image file name, or None for types the server refuses.
pub fn image_mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next()?.to_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}
