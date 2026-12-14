//! Runs page calls off the UI thread. Page calls go through one worker in order, so saves never
//! overtake each other. Images and uploads get their own short threads. Sync has its own thread.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};

use eframe::egui::{self, ColorImage};
use serde_json::Value;

use crate::api::{Api, ApiError, Hit, Page, Result, Summary};
use crate::demo::Demo;
use crate::plan::Plan;
use crate::store::Store;

/// The pages on this computer, and the Soroi connection when there is one.
#[derive(Clone)]
pub struct Local {
    pub store: Arc<Mutex<Store>>,
    pub cloud: Arc<Mutex<Option<Api>>>,
}

impl Local {
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn api(&self) -> Option<Api> {
        self.cloud.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[derive(Clone)]
pub enum Backend {
    Local(Local),
    Demo(Arc<Mutex<Demo>>),
}

impl Backend {
    /// The Notes web address for share links and "Open on the web".
    pub fn base(&self) -> String {
        match self {
            Backend::Local(l) => l.api().map_or(crate::account::DEFAULT_SERVER.to_string(), |a| a.base),
            Backend::Demo(_) => crate::account::DEFAULT_SERVER.to_string(),
        }
    }

    /// The page on the web, once it is on the server.
    pub fn web_url(&self, id: &str) -> Option<String> {
        let rid = match self {
            Backend::Local(l) => l.store().find(id)?.remote_id.clone()?,
            Backend::Demo(_) => id.to_string(),
        };
        Some(format!("{}/p/{rid}", self.base()))
    }

    fn demo<T>(d: &Arc<Mutex<Demo>>, f: impl FnOnce(&mut Demo) -> T) -> T {
        f(&mut d.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        match self {
            Backend::Local(l) => Ok(l.store().list()),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.list())),
        }
    }

    pub fn get(&self, id: &str) -> Result<Page> {
        match self {
            Backend::Local(l) => l.store().get(id),
            Backend::Demo(d) => Backend::demo(d, |d| d.get(id)),
        }
    }

    pub fn create(&self, title: &str) -> Result<Summary> {
        match self {
            Backend::Local(l) => Ok(l.store().create(title)),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.create(title))),
        }
    }

    pub fn insert(&self, title: &str, doc: Value) -> Result<Summary> {
        match self {
            Backend::Local(l) => Ok(l.store().insert(title, doc)),
            Backend::Demo(d) => Backend::demo(d, |d| {
                let s = d.create(title);
                d.update(&s.id, None, Some(&doc))
            }),
        }
    }

    pub fn update(&self, id: &str, title: Option<&str>, doc: Option<&Value>) -> Result<Summary> {
        match self {
            Backend::Local(l) => l.store().update(id, title, doc),
            Backend::Demo(d) => Backend::demo(d, |d| d.update(id, title, doc)),
        }
    }

    pub fn set_plan(&self, id: &str, plan: Plan) -> Result<Summary> {
        match self {
            Backend::Local(l) => l.store().set_plan(id, plan),
            Backend::Demo(d) => Backend::demo(d, |d| d.set_plan(id, plan)),
        }
    }

    fn remove(&self, id: &str) -> Result<()> {
        match self {
            Backend::Local(l) => l.store().remove(id),
            Backend::Demo(d) => Backend::demo(d, |d| d.remove(id)),
        }
        Ok(())
    }

    fn search(&self, q: &str) -> Result<Vec<Hit>> {
        match self {
            Backend::Local(l) => Ok(l.store().search(q)),
            Backend::Demo(d) => Ok(Backend::demo(d, |d| d.search(q))),
        }
    }

    /// Share links live on the server, so sharing needs a connected account and a synced page.
    fn set_shared(&self, id: &str, shared: bool) -> Result<Option<String>> {
        match self {
            Backend::Local(l) => {
                let api = l
                    .api()
                    .ok_or(ApiError::Server("Connect to Soroi in Settings to share pages.".into()))?;
                let rid = l
                    .store()
                    .find(id)
                    .and_then(|p| p.remote_id.clone())
                    .ok_or(ApiError::Server("This page has not synced yet. Try again in a minute.".into()))?;
                let share = api.set_shared(&rid, shared)?;
                l.store().set_share(id, share.clone());
                Ok(share)
            }
            Backend::Demo(d) => Backend::demo(d, |d| d.set_shared(id, shared)),
        }
    }

    /// Local images come from the data folder. Server images come from the cache, else from the server.
    fn file(&self, src: &str) -> Result<Vec<u8>> {
        match self {
            Backend::Local(l) => {
                if let Some(bytes) = l.store().file(src) {
                    return Ok(bytes);
                }
                if src.starts_with("local:") {
                    return Err(ApiError::Server("The image file is gone from this computer.".into()));
                }
                if src.starts_with('/') {
                    let api = l
                        .api()
                        .ok_or(ApiError::Server("Connect to Soroi in Settings to load this image.".into()))?;
                    let bytes = api.file(src)?;
                    l.store().cache_file(src, &bytes);
                    return Ok(bytes);
                }
                crate::api::fetch_public(src)
            }
            Backend::Demo(d) => Backend::demo(d, |d| d.file(src)),
        }
    }

    fn upload(&self, bytes: &[u8], _mime: &str, name: &str) -> Result<String> {
        match self {
            Backend::Local(l) => l.store().save_image(bytes, name),
            Backend::Demo(_) => Err(ApiError::Server("The demo does not store images.".into())),
        }
    }
}

pub enum Cmd {
    List,
    Get(String),
    Create(String),
    /// A page with a title and a text, from `soroi-notes --add`.
    Insert(String, Value),
    Update {
        id: String,
        title: Option<String>,
        doc: Option<Value>,
        rev: u64,
    },
    Plan(String, Plan),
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
    Planned(Summary),
    Removed(String),
    Hits(u64, Vec<Hit>),
    Shared(String, Option<String>),
    Image(String, std::result::Result<ColorImage, String>),
    Uploaded { url: String, ticket: u64 },
    UploadFailed { ticket: u64, error: String },
    Failed(ApiError),
    Syncing,
    Synced(Result<crate::sync::Outcome>),
}

pub struct Worker {
    pub backend: Backend,
    tx: Sender<Cmd>,
    sync_tx: Option<Sender<()>>,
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
        let sync_tx = match &backend {
            Backend::Local(l) => Some(crate::sync::spawn(l.store.clone(), l.cloud.clone(), msg_tx.clone(), ctx.clone())),
            Backend::Demo(_) => None,
        };
        Worker {
            backend,
            tx,
            sync_tx,
            msg_tx,
            rx,
            ctx,
        }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Asks for a sync soon. Nothing happens without a connected account.
    pub fn sync(&self) {
        if let Some(tx) = &self.sync_tx {
            let _ = tx.send(());
        }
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
    /// Asks for an image file with the system file dialog, then uploads it. Linux uses zenity,
    /// macOS its own dialog through osascript. Cancel removes the placeholder without a message.
    pub fn pick_and_upload(&self, ticket: u64) {
        let (b, out, ctx) = (self.backend.clone(), self.msg_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let picked = if cfg!(target_os = "macos") {
                std::process::Command::new("osascript")
                    .args(["-e", r#"POSIX path of (choose file with prompt "Add an image" of type {"public.image"})"#])
                    .output()
            } else {
                std::process::Command::new("zenity")
                    .args([
                        "--file-selection",
                        "--title=Add an image",
                        "--file-filter=Images | *.png *.jpg *.jpeg *.gif *.webp *.avif",
                    ])
                    .output()
            };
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
        Cmd::Insert(title, doc) => b.insert(&title, doc).map_or_else(Msg::Failed, Msg::Created),
        Cmd::Update { id, title, doc, rev } => match b.update(&id, title.as_deref(), doc.as_ref()) {
            Ok(summary) => Msg::Saved { id, rev, summary },
            Err(error) => Msg::SaveFailed { id, error },
        },
        Cmd::Plan(id, plan) => b.set_plan(&id, plan).map_or_else(Msg::Failed, Msg::Planned),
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
