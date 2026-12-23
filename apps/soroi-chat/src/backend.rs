//! The threads behind the window. Reads and writes have one thread each, so messages go out in order
//! and a slow page never holds one back. Pictures load on threads of their own.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage};

use crate::api::{Api, Chat, MAX_FILE, Outgoing, Page, Result};
use crate::files::Cache;
use crate::live::Signal;
use crate::model::{Attachment, CustomEmoji, Listed, Member, Message, Notice, Reaction, Room, RoomInfo};
use crate::notify::{self, Note};
use crate::{emoji, files, live};

/// What the app loads. Also the key that keeps one load of a kind running at a time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Load {
    Rooms,
    Room(String),
    AllRooms,
    Members,
    Emojis,
    Messages(String, Option<i64>),
    Thread(String),
    Activity,
}

pub enum Loaded {
    Rooms(Vec<Room>),
    Room(RoomInfo),
    AllRooms(Vec<Listed>),
    Members(Vec<Member>),
    Emojis(Vec<CustomEmoji>),
    Messages(Page),
    Thread(Message, Vec<Message>),
    Activity(Vec<Notice>),
}

#[derive(Clone, Debug)]
pub enum Write {
    Send(Outgoing),
    /// The message, its new text and the composer it was written in.
    Edit(String, String, String),
    Delete(String),
    React(String, String, bool),
    MarkRead(String, i64),
    Create(String, String),
    Join(String),
    Leave(String),
    OpenDirect(String),
}

pub enum Written {
    Message(Box<Message>),
    Reactions(Vec<Reaction>),
    /// The channel to open.
    Room(String),
    Done,
}

pub enum Msg {
    Loaded(Load, Result<Loaded>),
    Written(Write, Result<Written>),
    Live(Signal),
    /// A picture by its server path.
    Picture(String, std::result::Result<ColorImage, String>),
    Uploaded(u64, Result<Attachment>),
    /// The channel and the composer that the files were picked for.
    Picked(String, String, std::result::Result<Vec<PathBuf>, String>),
    Toast(String),
    /// A click on a notification: the channel and the thread.
    Clicked(String, Option<String>),
}

pub struct Worker {
    pub chat: Arc<dyn Chat>,
    loads: Sender<Load>,
    writes: Sender<Write>,
    pictures: Sender<String>,
    notes: Sender<(Note, String, Option<String>)>,
    out: Sender<Msg>,
    pub rx: Receiver<Msg>,
    ctx: egui::Context,
    pub cache: Cache,
}

/// Sends to the window and wakes it.
#[derive(Clone)]
pub struct Out {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Out {
    pub fn send(&self, msg: Msg) -> bool {
        let ok = self.tx.send(msg).is_ok();
        self.ctx.request_repaint();
        ok
    }
}

fn queue<T: Send + 'static>(out: &Out, run: impl Fn(T) -> Msg + Send + 'static) -> Sender<T> {
    let (tx, rx) = channel::<T>();
    let out = out.clone();
    std::thread::spawn(move || {
        for job in rx {
            if !out.send(run(job)) {
                return;
            }
        }
    });
    tx
}

impl Worker {
    pub fn server(api: Api, ctx: &egui::Context) -> Worker {
        let live = api.clone();
        let w = Worker::new(ctx, |_| Arc::new(api));
        let out = w.out();
        live::spawn(live, move |s| out.send(Msg::Live(s)));
        w
    }

    /// `make` gets the way to send live signals.
    pub fn new(ctx: &egui::Context, make: impl FnOnce(Out) -> Arc<dyn Chat>) -> Worker {
        let (tx, rx) = channel();
        let out = Out {
            tx: tx.clone(),
            ctx: ctx.clone(),
        };
        let chat = make(out.clone());
        let c = chat.clone();
        let loads = queue(&out, move |l: Load| {
            let r = load(&*c, &l);
            Msg::Loaded(l, r)
        });
        let c = chat.clone();
        let writes = queue(&out, move |w: Write| {
            let r = write(&*c, &w);
            Msg::Written(w, r)
        });
        let cache = Cache::new(files::cache_dir());
        let (pictures, jobs) = channel::<String>();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..4 {
            let (jobs, out, c, cache) = (jobs.clone(), out.clone(), chat.clone(), cache.clone());
            std::thread::spawn(move || {
                loop {
                    let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(path) = job else { return };
                    let picture = bytes(&*c, &cache, &path).map_err(|e| e.to_string()).and_then(|b| decode(&b));
                    if !out.send(Msg::Picture(path, picture)) {
                        return;
                    }
                }
            });
        }
        Worker {
            chat,
            loads,
            writes,
            pictures,
            notes: notes(&out),
            out: tx,
            rx,
            ctx: ctx.clone(),
            cache,
        }
    }

    fn out(&self) -> Out {
        Out {
            tx: self.out.clone(),
            ctx: self.ctx.clone(),
        }
    }

    pub fn load(&self, l: Load) {
        let _ = self.loads.send(l);
    }

    pub fn write(&self, w: Write) {
        let _ = self.writes.send(w);
    }

    pub fn picture(&self, path: &str) {
        let _ = self.pictures.send(path.to_string());
    }

    pub fn notify(&self, note: Note, room: String, thread: Option<String>) {
        let _ = self.notes.send((note, room, thread));
    }

    pub fn upload(&self, ticket: u64, room: String, name: String, bytes: Vec<u8>) {
        let (c, out) = (self.chat.clone(), self.out());
        std::thread::spawn(move || {
            let size = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()
                .ok()
                .and_then(|r| r.into_dimensions().ok());
            out.send(Msg::Uploaded(ticket, c.upload(&room, &name, &bytes, size)));
        });
    }

    /// Asks for files with the system dialog, for the composer `key` in `room`.
    pub fn pick(&self, room: String, key: String) {
        let out = self.out();
        std::thread::spawn(move || out.send(Msg::Picked(room, key, files::pick())));
    }

    /// Opens a file with another app, or saves it to Downloads.
    pub fn open(&self, f: Attachment, save: bool) {
        let (c, out, cache) = (self.chat.clone(), self.out(), self.cache.clone());
        std::thread::spawn(move || {
            let done = bytes(&*c, &cache, &file_path(&f.id)).map_err(|e| e.to_string()).and_then(|b| {
                if save {
                    files::save(&f.name, &b).map(|p| Some(format!("Saved as {}.", p.display())))
                } else if files::opens(&f.name, &b) {
                    cache.open(&f.id, &f.name, &b).map(|()| None)
                } else {
                    files::save(&f.name, &b).map(|p| Some(format!("Chat does not open this kind of file. It is saved as {}.", p.display())))
                }
            });
            if let Some(text) = done.unwrap_or_else(|e| Some(format!("{} did not open: {e}", f.name))) {
                out.send(Msg::Toast(text));
            }
        });
    }
}

pub fn file_path(id: &str) -> String {
    format!("/api/files/{id}")
}

pub fn emoji_path(id: &str) -> String {
    format!("/api/emojis/{id}")
}

pub fn noto_path(key: &str) -> String {
    format!("/emoji/noto-17/s/{key}.webp")
}

fn bytes(c: &dyn Chat, cache: &Cache, path: &str) -> Result<Vec<u8>> {
    if let Some(b) = path
        .strip_prefix("/emoji/noto-17/s/")
        .and_then(|p| p.strip_suffix(".webp"))
        .and_then(emoji::bundled)
    {
        return Ok(b.to_vec());
    }
    if let Some(b) = cache.read(path) {
        return Ok(b);
    }
    let b = c.bytes(path)?;
    // The demo makes up its files on each start.
    if !path.contains("demo") {
        cache.write(path, &b);
    }
    Ok(b)
}

/// Decodes a picture. Big ones shrink to 1800 px, enough for the window.
fn decode(bytes: &[u8]) -> std::result::Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "This picture does not show here.".to_string())?;
    let img = if img.width().max(img.height()) > 1800 {
        img.thumbnail(1800, 1800)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Shows notifications and passes clicks on them back.
fn notes(out: &Out) -> Sender<(Note, String, Option<String>)> {
    let (tx, rx) = channel::<(Note, String, Option<String>)>();
    let out = out.clone();
    std::thread::spawn(move || {
        // The listener starts with the first notification.
        let Ok(first) = rx.recv() else { return };
        let shown = Arc::new(Mutex::new(Vec::<(notify::Shown, String, Option<String>)>::new()));
        let (clicks, clicked) = channel();
        notify::listen(clicks);
        let list = shown.clone();
        std::thread::spawn(move || {
            for on in clicked {
                let mut list = list.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(i) = list.iter().position(|(s, ..)| *s == on) {
                    let (_, room, thread) = list.remove(i);
                    if !out.send(Msg::Clicked(room, thread)) {
                        return;
                    }
                }
            }
        });
        for (note, room, thread) in std::iter::once(first).chain(rx) {
            match notify::send(&note) {
                Ok(s) => {
                    let mut list = shown.lock().unwrap_or_else(|e| e.into_inner());
                    list.push((s, room, thread));
                    if list.len() > 50 {
                        list.remove(0);
                    }
                }
                Err(e) => eprintln!("soroi-chat: no notification: {e}"),
            }
        }
    });
    tx
}

fn load(c: &dyn Chat, l: &Load) -> Result<Loaded> {
    Ok(match l {
        Load::Rooms => Loaded::Rooms(c.rooms()?),
        Load::Room(id) => Loaded::Room(c.room(id)?),
        Load::AllRooms => Loaded::AllRooms(c.all_rooms()?),
        Load::Members => Loaded::Members(c.members()?),
        Load::Emojis => Loaded::Emojis(c.emojis()?),
        Load::Messages(room, before) => Loaded::Messages(c.messages(room, *before)?),
        Load::Thread(root) => {
            let (root, replies) = c.thread(root)?;
            Loaded::Thread(root, replies)
        }
        Load::Activity => Loaded::Activity(c.activity()?),
    })
}

fn write(c: &dyn Chat, w: &Write) -> Result<Written> {
    Ok(match w {
        Write::Send(out) => Written::Message(Box::new(c.send(out)?)),
        Write::Edit(id, body, _) => Written::Message(Box::new(c.edit(id, body)?)),
        Write::Delete(id) => {
            c.delete(id)?;
            Written::Done
        }
        Write::React(id, emoji, on) => Written::Reactions(c.react(id, emoji, *on)?),
        Write::MarkRead(room, seq) => {
            c.mark_read(room, *seq)?;
            Written::Done
        }
        Write::Create(name, topic) => Written::Room(c.create_room(name, topic)?),
        Write::Join(room) => {
            c.join(room)?;
            Written::Done
        }
        Write::Leave(room) => {
            c.leave(room)?;
            Written::Done
        }
        Write::OpenDirect(user) => Written::Room(c.open_direct(user)?),
    })
}

/// Reads a file that the person picked or dropped.
pub fn read_file(path: &std::path::Path) -> std::result::Result<(String, Vec<u8>), String> {
    let name = path.file_name().map_or("file".into(), |n| n.to_string_lossy().to_string());
    let meta = std::fs::metadata(path).map_err(|e| format!("{name}: {e}"))?;
    if meta.is_dir() {
        return Err(format!("{name} is a folder. Send files one by one, or a zip."));
    }
    if meta.len() > MAX_FILE {
        return Err(format!("{name} is too big. Files can be up to 50 MB."));
    }
    std::fs::read(path).map(|b| (name.clone(), b)).map_err(|e| format!("{name}: {e}"))
}
