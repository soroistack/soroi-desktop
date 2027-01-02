//! The threads behind the window. Writes have one thread, so messages go out in order. Reads and
//! pictures have more threads of their own, so a slow answer never holds another one back.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::api::{Chat, MAX_FILE, Outgoing, Page, Result};
use crate::files::Cache;
use crate::live::Signal;
use crate::model::{Ask, Asks, Attachment, CustomEmoji, Listed, Member, Message, Notice, Reaction, Room, RoomInfo};
use crate::pictures::Picture;
use crate::{emoji, files};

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
    Asks,
}

pub enum Loaded {
    Rooms(Vec<Room>),
    Room(RoomInfo),
    AllRooms(Vec<Listed>),
    Members(Vec<Member>),
    Emojis(Vec<CustomEmoji>),
    Messages(Page),
    Thread(Box<Message>, Vec<Message>),
    Activity(Vec<Notice>),
    Asks(Asks),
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
    Ask(String),
    Withdraw(String),
    Answer(Ask, bool),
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
    Picture(String, std::result::Result<Picture, String>),
    Uploaded(u64, Result<Attachment>),
    /// The channel and the composer that the files were picked for.
    Picked(String, String, std::result::Result<Vec<PathBuf>, String>),
    Toast(String),
}

pub struct Worker {
    pub chat: Arc<dyn Chat>,
    loads: Sender<Load>,
    writes: Sender<Write>,
    pictures: Sender<String>,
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

fn queue<T: Send + 'static>(out: &Out, threads: usize, run: impl Fn(T) -> Msg + Send + Sync + 'static) -> Sender<T> {
    let (tx, rx) = channel::<T>();
    let shared = Arc::new((Mutex::new(rx), run));
    for _ in 0..threads {
        let (shared, out) = (shared.clone(), out.clone());
        std::thread::spawn(move || {
            loop {
                let job = shared.0.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok(job) = job else { return };
                if !out.send((shared.1)(job)) {
                    return;
                }
            }
        });
    }
    tx
}

impl Worker {
    pub fn new(ctx: &egui::Context, chat: Arc<dyn Chat>) -> Worker {
        let (tx, rx) = channel();
        let out = Out {
            tx: tx.clone(),
            ctx: ctx.clone(),
        };
        let c = chat.clone();
        let loads = queue(&out, 4, move |l: Load| {
            let r = load(&*c, &l);
            Msg::Loaded(l, r)
        });
        let c = chat.clone();
        let writes = queue(&out, 1, move |w: Write| {
            let r = write(&*c, &w);
            Msg::Written(w, r)
        });
        let cache = Cache::new(files::cache_dir());
        let (c, disk) = (chat.clone(), cache.clone());
        let pictures = queue(&out, 4, move |path: String| {
            let picture = bytes(&*c, &disk, &path)
                .map_err(|e| e.to_string())
                .and_then(|b| Picture::decode(&b));
            Msg::Picture(path, picture)
        });
        Worker {
            chat,
            loads,
            writes,
            pictures,
            out: tx,
            rx,
            ctx: ctx.clone(),
            cache,
        }
    }

    pub fn out(&self) -> Out {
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
            Loaded::Thread(Box::new(root), replies)
        }
        Load::Activity => Loaded::Activity(c.activity()?),
        Load::Asks => Loaded::Asks(c.asks()?),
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
        Write::Ask(email) => c.ask(email)?.map_or(Written::Done, Written::Room),
        Write::Withdraw(id) => {
            c.withdraw(id)?;
            Written::Done
        }
        Write::Answer(ask, yes) => c.answer(ask, *yes)?.map_or(Written::Done, Written::Room),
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
