//! What the window shows: channels, messages, the open thread and the texts being written. It takes the
//! worker's answers and live signals, and asks for what is missing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::account::Account;
use crate::api::{ApiError, Outgoing};
use crate::backend::{Load, Loaded, Msg, Worker, Write, Written, read_file};
use crate::compose::{Composer, Upload, UploadState};
use crate::drafts::Drafts;
use crate::emoji;
use crate::live::Signal;
use crate::model::{self, Attachment, CustomEmoji, Listed, Member, Message, Notice, Room, RoomInfo};
use crate::notify::Note;
use crate::pictures::Pictures;
use crate::text;
use crate::views::list::Rows;

/// One page of messages on the server.
const PAGE: usize = 50;
const RECENT: usize = 27;
/// The wait after a call that got no connection. The live connection can stay up meanwhile.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5000 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Room,
    Activity,
    Browse,
}

/// The loaded part of one channel. It stays in memory, so going back to a channel shows it at once.
#[derive(Default)]
pub struct Open {
    pub info: Option<RoomInfo>,
    pub list: Vec<Message>,
    /// Older messages exist before this seq.
    pub older: Option<i64>,
    pub loaded: bool,
    pub error: Option<String>,
    /// Messages after this seq are below the "New" line.
    pub line: Option<i64>,
    marked: i64,
    /// The channel and its messages loaded again since the person opened it.
    fresh_info: bool,
    fresh_list: bool,
}

impl Open {
    fn fresh(&self) -> bool {
        self.fresh_info && self.fresh_list
    }

    /// Forgets the oldest `n` messages. They load again when the person scrolls up.
    fn forget(&mut self, n: usize) {
        self.list.drain(..n);
        self.older = self.list.first().map(|m| m.seq);
    }
}

pub struct Thread {
    pub root: String,
    pub first: Option<Message>,
    pub replies: Vec<Message>,
}

/// A sent message that the server did not confirm yet.
pub struct Pending {
    pub out: Outgoing,
    pub at: i64,
    pub files: Vec<Attachment>,
    pub failed: Option<ApiError>,
}

/// The message picked with the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub thread: bool,
    pub id: String,
}

pub enum Effect {
    Toast(String),
    SignedOut,
    /// A notification was clicked.
    Focus,
}

pub struct Client {
    pub worker: Worker,
    pub account: Option<Account>,
    pub demo: bool,
    /// The id of the person who uses the app.
    pub me: String,
    pub members: Vec<Member>,
    pub emojis: Vec<CustomEmoji>,
    pub rooms: Vec<Room>,
    pub rooms_loaded: bool,
    pub all_rooms: Vec<Listed>,
    pub activity: Vec<Notice>,
    pub error: Option<String>,
    pub view: View,
    pub room: Option<String>,
    pub open: HashMap<String, Open>,
    pub thread: Option<Thread>,
    /// Changes with everything that the lists of messages show.
    pub rev: u64,
    pub rows: RefCell<Rows>,
    pub thread_rows: RefCell<Rows>,
    pub pending: Vec<Pending>,
    /// Texts being written, by channel id or thread root id.
    pub composers: HashMap<String, Composer>,
    pub cursor: Option<Cursor>,
    pub online: bool,
    pub focused: bool,
    pub notifications: bool,
    pub pictures: Pictures,
    pub recent: Vec<String>,
    /// The composer that gets the keyboard on the next frame.
    pub focus: Option<String>,
    /// Scrolls the open channel to its newest message.
    pub to_bottom: bool,
    loading: HashMap<Load, bool>,
    /// When to catch up after a call got no connection.
    again: Option<Instant>,
    /// Read marks the server did not get, by channel.
    unmarked: HashMap<String, i64>,
    /// The newest notice the app knows. Later ones give a notification.
    notified: Option<i64>,
    ticket: u64,
    /// None in the demo, which saves nothing.
    pub drafts: Option<Drafts>,
    effects: Vec<Effect>,
}

impl Client {
    pub fn new(worker: Worker, account: Option<Account>, demo: bool, notifications: bool) -> Client {
        let recent = if demo { Vec::new() } else { emoji::load_recent() };
        let me = if demo {
            crate::demo::ME.into()
        } else {
            account.as_ref().map_or(String::new(), |a| a.user.clone())
        };
        let mut c = Client {
            worker,
            account,
            demo,
            me,
            members: Vec::new(),
            emojis: Vec::new(),
            rooms: Vec::new(),
            rooms_loaded: false,
            all_rooms: Vec::new(),
            activity: Vec::new(),
            error: None,
            view: View::Room,
            room: None,
            open: HashMap::new(),
            thread: None,
            rev: 0,
            rows: RefCell::default(),
            thread_rows: RefCell::default(),
            pending: Vec::new(),
            composers: HashMap::new(),
            cursor: None,
            online: true,
            focused: true,
            notifications,
            pictures: Pictures::default(),
            recent,
            focus: None,
            to_bottom: false,
            loading: HashMap::new(),
            again: None,
            unmarked: HashMap::new(),
            notified: None,
            ticket: 0,
            drafts: None,
            effects: Vec::new(),
        };
        c.refresh();
        c
    }

    fn refresh(&mut self) {
        for l in [Load::Members, Load::Rooms, Load::Emojis, Load::Activity] {
            self.load(l);
        }
        if let Some(id) = self.room.clone() {
            self.load(Load::Room(id.clone()));
            self.load(Load::Messages(id, None));
        }
        if let Some(t) = &self.thread {
            self.load(Load::Thread(t.root.clone()));
        }
        if self.view == View::Browse {
            self.load(Load::AllRooms);
        }
        self.pictures.trim();
    }

    /// Sends and loads again what failed without a connection.
    fn catch_up(&mut self) {
        self.again = None;
        let unsent = |p: &&Pending| matches!(p.failed, Some(ApiError::Network(_)));
        let ids: Vec<_> = self.pending.iter().filter(unsent).map(|p| p.out.id.clone()).collect();
        ids.iter().for_each(|id| self.retry(id));
        for (room, seq) in self.unmarked.drain() {
            self.worker.write(Write::MarkRead(room, seq));
        }
        self.refresh();
    }

    /// Something waits for an answer or for its next try.
    pub fn waits(&self) -> bool {
        !self.pending.is_empty() || (self.online && self.again.is_some())
    }

    /// Loads once at a time. A second request while one runs loads again after it.
    pub fn load(&mut self, l: Load) {
        match self.loading.get_mut(&l) {
            Some(again) => *again = true,
            None => {
                self.loading.insert(l.clone(), false);
                self.worker.load(l);
            }
        }
    }

    pub fn is_loading(&self, l: &Load) -> bool {
        self.loading.contains_key(l)
    }

    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    pub fn name(&self, id: &str) -> String {
        self.member(id).map_or("Someone".into(), |m| m.shown().to_string())
    }

    pub fn author(&self, m: &Message) -> String {
        m.bot.clone().unwrap_or_else(|| self.name(&m.author))
    }

    /// "design-review", or the names in a direct message.
    pub fn title(&self, direct: bool, name: &str, people: &[String]) -> String {
        if !direct {
            return name.to_string();
        }
        let others: Vec<String> = people.iter().filter(|p| **p != self.me).map(|p| self.name(p)).collect();
        if others.is_empty() {
            "Notes to yourself".into()
        } else {
            others.join(", ")
        }
    }

    pub fn room_title(&self, r: &Room) -> String {
        self.title(r.direct, &r.name, &r.people)
    }

    pub fn current(&self) -> Option<&Open> {
        self.open.get(self.room.as_ref()?)
    }

    pub fn can_write(&self) -> bool {
        self.current()
            .and_then(|o| o.info.as_ref())
            .is_some_and(|i| !i.archived && (i.joined || i.direct))
    }

    /// A loaded message of the open channel or thread.
    pub fn message(&self, id: &str) -> Option<&Message> {
        let t = self.thread.as_ref();
        let list = self.current().map(|o| o.list.iter()).into_iter().flatten();
        list.chain(t.and_then(|t| t.first.as_ref()))
            .chain(t.map(|t| t.replies.iter()).into_iter().flatten())
            .find(|m| m.id == id)
    }

    fn change(&mut self, id: &str, f: impl Fn(&mut Message)) {
        self.rev += 1;
        for o in self.open.values_mut() {
            o.list.iter_mut().filter(|m| m.id == id).for_each(&f);
        }
        if let Some(t) = &mut self.thread {
            t.first.iter_mut().chain(&mut t.replies).filter(|m| m.id == id).for_each(&f);
        }
    }

    pub fn open_room(&mut self, id: &str) {
        self.view = View::Room;
        self.focus = Some(id.to_string());
        self.to_bottom = true;
        self.cursor = None;
        if self.room.as_deref() == Some(id) {
            return;
        }
        self.thread = None;
        if let Some(o) = self
            .room
            .as_ref()
            .and_then(|id| self.open.get_mut(id))
            .filter(|o| o.list.len() > PAGE)
        {
            o.forget(o.list.len() - PAGE);
        }
        self.room = Some(id.to_string());
        self.rows.take();
        let o = self.open.entry(id.to_string()).or_default();
        o.line = None;
        o.fresh_info = false;
        o.fresh_list = false;
        o.error = None;
        self.pictures.trim();
        self.load(Load::Room(id.to_string()));
        self.load(Load::Messages(id.to_string(), None));
    }

    pub fn open_thread(&mut self, room: &str, root: &str) {
        self.open_room(room);
        if self.thread.as_ref().is_none_or(|t| t.root != root) {
            let first = self.current().and_then(|o| o.list.iter().find(|m| m.id == root)).cloned();
            self.thread = Some(Thread {
                root: root.into(),
                first,
                replies: Vec::new(),
            });
        }
        self.to_bottom = false;
        self.focus = Some(root.to_string());
        self.load(Load::Thread(root.to_string()));
    }

    pub fn close_thread(&mut self) {
        self.thread = None;
        self.cursor = None;
        self.focus = self.room.clone();
    }

    pub fn show(&mut self, view: View) {
        self.view = view;
        self.cursor = None;
        self.load(if view == View::Browse { Load::AllRooms } else { Load::Activity });
    }

    pub fn load_older(&mut self) {
        // The list asks on every frame, so a failed load waits for its turn.
        if self.again.is_some() {
            return;
        }
        let Some(id) = self.room.clone() else { return };
        if let Some(before) = self.current().and_then(|o| o.older) {
            self.load(Load::Messages(id, Some(before)));
        }
    }

    /// Forgets old messages while the person is at the newest ones, except the page above the view.
    pub fn forget_above(&mut self, id: &str, first: usize) {
        if first >= 2 * PAGE
            && let Some(o) = self.open.get_mut(id)
        {
            o.forget(first - PAGE);
            self.rev += 1;
        }
    }

    /// The next channel in the sidebar order, or the next one with unread messages.
    pub fn step(&mut self, down: bool, unread: bool) {
        let n = self.rooms.len();
        let at = self.rooms.iter().position(|r| Some(&r.id) == self.room.as_ref());
        let next = (1..=n)
            .map(|i| match (at, down) {
                (Some(at), true) => (at + i) % n,
                (Some(at), false) => (at + n - i) % n,
                (None, true) => i - 1,
                (None, false) => n - i,
            })
            .find(|i| !unread || self.rooms[*i].unread);
        if let Some(id) = next.map(|i| self.rooms[i].id.clone()) {
            self.open_room(&id);
        }
    }

    /// Moves the keyboard to another message. Past the newest one it goes back to the composer.
    pub fn move_cursor(&mut self, up: bool) {
        let thread = self.cursor.as_ref().map_or(self.thread.is_some(), |c| c.thread);
        let ids: Vec<&String> = match (&self.thread, thread) {
            (Some(t), true) => t.first.iter().chain(&t.replies).map(|m| &m.id).collect(),
            _ => self
                .current()
                .map_or(Vec::new(), |o| o.list.iter().filter(|m| !m.deleted).map(|m| &m.id).collect()),
        };
        let at = self.cursor.as_ref().and_then(|c| ids.iter().position(|id| **id == c.id));
        let next = match (at, up) {
            (None, _) => ids.len().checked_sub(1),
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) => (i + 1 < ids.len()).then_some(i + 1),
        };
        self.cursor = next.map(|i| Cursor {
            thread,
            id: ids[i].clone(),
        });
        if self.cursor.is_none() {
            self.focus = self.key(thread);
        }
    }

    /// The composer of the channel, or of the thread.
    pub fn key(&self, thread: bool) -> Option<String> {
        if thread {
            self.thread.as_ref().map(|t| t.root.clone())
        } else {
            self.room.clone()
        }
    }

    fn toast(&mut self, s: impl Into<String>) {
        self.effects.push(Effect::Toast(s.into()));
    }

    pub fn send(&mut self, key: &str) {
        let Some(room) = self.room.clone() else { return };
        let Some(c) = self.composers.get_mut(key) else { return };
        if let Some(id) = c.editing.clone() {
            let body = c.text.trim().to_string();
            if body.is_empty() {
                return self.toast("Write something, or delete the message.");
            }
            c.stop_editing();
            self.change(&id, |m| {
                m.body = body.clone();
                m.edited = true;
            });
            return self.worker.write(Write::Edit(id, body, key.into()));
        }
        if c.is_empty() {
            return;
        }
        if c.uploading() {
            return self.toast("The files are still uploading.");
        }
        let done = std::mem::take(c);
        let files: Vec<Attachment> = done
            .files
            .into_iter()
            .filter_map(|f| match f.state {
                UploadState::Done(a) => Some(a),
                UploadState::Uploading => None,
            })
            .collect();
        let out = Outgoing {
            id: model::new_id(),
            parent: (key != room).then(|| key.to_string()),
            room,
            body: done.text.trim().to_string(),
            files: files.iter().map(|f| f.id.clone()).collect(),
        };
        self.to_bottom = out.parent.is_none();
        self.post(out, model::now_ms(), files);
    }

    pub fn post(&mut self, out: Outgoing, at: i64, files: Vec<Attachment>) {
        self.worker.write(Write::Send(out.clone()));
        self.pending.push(Pending {
            out,
            at,
            files,
            failed: None,
        });
    }

    /// A new number for a file that uploads.
    pub fn ticket(&mut self) -> u64 {
        self.ticket += 1;
        self.ticket
    }

    pub fn retry(&mut self, id: &str) {
        if let Some(p) = self.pending.iter_mut().find(|p| p.out.id == id) {
            p.failed = None;
            self.worker.write(Write::Send(p.out.clone()));
        }
    }

    pub fn start_edit(&mut self, id: &str) {
        let Some(m) = self.message(id).filter(|m| m.author == self.me && m.bot.is_none() && !m.deleted) else {
            return self.toast("You can only edit your own messages.");
        };
        let body = text::decode_mentions(&m.body, &|id| self.member(id).map(|p| p.label().to_string()));
        let in_thread = self.thread.as_ref().is_some_and(|t| m.parent.as_ref() == Some(&t.root));
        let Some(key) = self.key(in_thread) else { return };
        self.composers.entry(key.clone()).or_default().start_editing(id.to_string(), body);
        self.cursor = None;
        self.focus = Some(key);
    }

    pub fn can_delete(&self, m: &Message) -> bool {
        !m.deleted && (m.author == self.me || self.member(&self.me).is_some_and(|p| p.admin))
    }

    pub fn delete(&mut self, id: &str) {
        self.cursor = None;
        self.worker.write(Write::Delete(id.to_string()));
    }

    pub fn react(&mut self, id: &str, emoji: &str) {
        let Some(m) = self.message(id).filter(|m| !m.deleted) else { return };
        let on = !m.reactions.iter().any(|r| r.emoji == emoji && r.users.contains(&self.me));
        let me = self.me.clone();
        self.change(id, |m| model::react(&mut m.reactions, &me, emoji, on));
        self.worker.write(Write::React(id.to_string(), emoji.to_string(), on));
        if on {
            self.used(emoji);
        }
    }

    pub fn used(&mut self, emoji: &str) {
        self.recent.retain(|e| e != emoji);
        self.recent.insert(0, emoji.to_string());
        self.recent.truncate(RECENT);
        if !self.demo {
            emoji::save_recent(&self.recent);
        }
    }

    pub fn attach(&mut self, room: &str, key: &str, name: String, bytes: Vec<u8>) {
        let ticket = self.ticket();
        let c = self.composers.entry(key.to_string()).or_default();
        if c.editing.is_some() {
            return self.toast("Finish editing first. An edit changes only the text.");
        }
        c.files.push(Upload {
            ticket,
            name: name.clone(),
            size: bytes.len() as u64,
            state: UploadState::Uploading,
        });
        self.worker.upload(ticket, room.to_string(), name, bytes);
    }

    pub fn attach_paths(&mut self, room: &str, key: &str, paths: &[std::path::PathBuf]) {
        for p in paths {
            match read_file(p) {
                Ok((name, bytes)) => self.attach(room, key, name, bytes),
                Err(e) => self.toast(e),
            }
        }
    }

    /// Moves the "New" line when the window loses the focus.
    pub fn set_focus(&mut self, focused: bool) {
        let left = std::mem::replace(&mut self.focused, focused) && !focused;
        if left
            && self.view == View::Room
            && let Some(o) = self.room.as_ref().and_then(|id| self.open.get_mut(id)).filter(|o| o.fresh())
        {
            o.line = Some(o.marked);
        }
    }

    /// Asks for the pictures that the views miss, and marks the channel on screen as read.
    pub fn tick(&mut self) {
        for path in self.pictures.take_wanted() {
            self.worker.picture(&path);
        }
        if self.view != View::Room {
            return;
        }
        let Some(id) = self.room.clone() else { return };
        let replies = self.thread.iter().flat_map(|t| &t.replies).map(|m| m.seq).max().unwrap_or(0);
        let Some(o) = self.open.get_mut(&id) else { return };
        let joined = o.info.as_ref().is_some_and(|i| i.joined);
        if !self.focused || !o.fresh() || !joined {
            return;
        }
        let newest = o.list.iter().map(|m| m.seq.max(m.last_reply_seq)).max().unwrap_or(0).max(replies);
        if newest > o.marked {
            o.marked = newest;
            self.worker.write(Write::MarkRead(id.clone(), newest));
            self.clear_unread(&id);
        }
    }

    fn clear_unread(&mut self, id: &str) {
        if let Some(r) = self.rooms.iter_mut().find(|r| r.id == id) {
            r.unread = false;
            r.notices = 0;
        }
    }

    fn reading(&self, room: &str) -> bool {
        self.focused && self.view == View::Room && self.room.as_deref() == Some(room)
    }

    /// Takes everything the worker sent since the last frame.
    pub fn take(&mut self, ctx: &egui::Context) -> Vec<Effect> {
        while let Ok(msg) = self.worker.rx.try_recv() {
            match msg {
                Msg::Loaded(l, result) => {
                    let again = self.loading.remove(&l).unwrap_or(false);
                    match result {
                        Ok(data) => self.loaded(&l, data),
                        Err(ApiError::Unauthorized) => self.effects.push(Effect::SignedOut),
                        Err(e) => self.not_loaded(&l, e),
                    }
                    if again {
                        self.load(l);
                    }
                }
                Msg::Written(_, Err(ApiError::Unauthorized)) => self.effects.push(Effect::SignedOut),
                Msg::Written(w, Ok(done)) => self.written(w, done),
                Msg::Written(w, Err(e)) => self.not_written(w, e),
                Msg::Live(s) => self.signal(s),
                Msg::Picture(path, result) => {
                    // A picture that failed shows as a file, which has another height.
                    self.rev += u64::from(result.is_err());
                    self.pictures.put(ctx, path, result);
                }
                Msg::Uploaded(ticket, result) => self.uploaded(ticket, result),
                Msg::Picked(room, key, Ok(paths)) => self.attach_paths(&room, &key, &paths),
                Msg::Picked(_, _, Err(e)) | Msg::Toast(e) => self.toast(e),
                Msg::Clicked(room, thread) => {
                    match thread {
                        Some(root) => self.open_thread(&room, &root),
                        None => self.open_room(&room),
                    }
                    self.effects.push(Effect::Focus);
                }
            }
        }
        if self.online && self.again.is_some_and(|at| at <= Instant::now()) {
            self.catch_up();
        }
        std::mem::take(&mut self.effects)
    }

    fn uploaded(&mut self, ticket: u64, result: Result<Attachment, ApiError>) {
        // The person may have removed the file meanwhile.
        for c in self.composers.values_mut() {
            let Some(i) = c.files.iter().position(|f| f.ticket == ticket) else {
                continue;
            };
            match result {
                Ok(a) => c.files[i].state = UploadState::Done(a),
                Err(e) => {
                    let name = c.files.remove(i).name;
                    self.toast(format!("{name} did not upload. {e}"));
                }
            }
            return;
        }
    }

    fn loaded(&mut self, l: &Load, data: Loaded) {
        self.rev += 1;
        match data {
            Loaded::Rooms(rooms) => {
                self.rooms = rooms;
                self.rooms_loaded = true;
                self.error = None;
                if let Some(id) = self.room.clone()
                    && self.reading(&id)
                {
                    self.clear_unread(&id);
                }
                if self.room.is_none()
                    && let Some(id) = self.rooms.first().map(|r| r.id.clone())
                {
                    self.open_room(&id);
                }
            }
            Loaded::Room(info) => {
                let o = self.open.entry(info.id.clone()).or_default();
                o.line = o.line.or(Some(info.last_read));
                o.marked = o.marked.max(info.last_read);
                o.info = Some(info);
                o.fresh_info = true;
            }
            Loaded::Messages((page, cursor)) => {
                let Load::Messages(room, before) = l else { return };
                let o = self.open.entry(room.clone()).or_default();
                let first = page.first().map(|m| m.seq);
                model::merge(&mut o.list, page, *before, cursor.is_none());
                if o.list.first().map(|m| m.seq) == first || first.is_none() {
                    o.older = cursor;
                }
                o.loaded = true;
                o.error = None;
                o.fresh_list |= before.is_none();
            }
            Loaded::Thread(first, replies) => {
                if let Some(t) = self.thread.as_mut().filter(|t| t.root == first.id) {
                    t.first = Some(first);
                    t.replies = replies;
                }
            }
            Loaded::Members(list) => self.members = list,
            Loaded::Emojis(list) => self.emojis = list,
            Loaded::AllRooms(list) => self.all_rooms = list,
            Loaded::Activity(list) => {
                self.activity = list;
                self.notify();
            }
        }
        let room = self.room.clone();
        let open = |id: &str| self.open.get(id);
        self.pending.retain(|p| {
            let list = open(&p.out.room).is_some_and(|o| o.list.iter().any(|m| m.id == p.out.id));
            let thread =
                room.as_ref() == Some(&p.out.room) && self.thread.as_ref().is_some_and(|t| t.replies.iter().any(|m| m.id == p.out.id));
            !list && !thread
        });
    }

    fn failed(&mut self, e: &ApiError) {
        if matches!(e, ApiError::Network(_)) {
            self.again.get_or_insert(Instant::now() + AGAIN);
        }
    }

    fn not_loaded(&mut self, l: &Load, e: ApiError) {
        self.failed(&e);
        match l {
            Load::Rooms if !self.rooms_loaded => self.error = Some(e.to_string()),
            Load::Room(id) | Load::Messages(id, None) => {
                if let Some(o) = self.open.get_mut(id).filter(|o| !o.loaded) {
                    o.error = Some(e.to_string());
                }
            }
            Load::Messages(_, Some(_)) => {
                self.again.get_or_insert(Instant::now() + AGAIN);
            }
            _ => eprintln!("soroi-chat: {l:?}: {e}"),
        }
    }

    /// Desktop notifications for new mentions and direct messages.
    fn notify(&mut self) {
        let newest = self.activity.iter().map(|n| n.message.seq).max().unwrap_or(0);
        let Some(known) = self.notified.replace(newest.max(self.notified.unwrap_or(0))) else {
            return;
        };
        if !self.notifications {
            return;
        }
        let new: Vec<&Notice> = self
            .activity
            .iter()
            .filter(|n| n.message.seq > known && (n.mentioned || n.direct) && n.message.author != self.me && !self.reading(&n.message.room))
            .collect();
        for (i, n) in new.iter().take(4).enumerate() {
            let m = &n.message;
            let who = self.author(m);
            let mut note = Note {
                app: "Chat",
                icon: "soroi-chat",
                title: if n.direct { who } else { format!("{who} in #{}", n.room_name) },
                body: self.preview(m, 200),
                actions: vec![("default", "Open")],
            };
            if i == 3 && new.len() > 4 {
                note.title = format!("{} more messages for you", new.len() - 3);
                note.body = "They are in Activity.".into();
            }
            self.worker.notify(note, m.room.clone(), m.parent.clone());
        }
    }

    /// The text of a message on one line. A message with only files names them.
    pub fn preview(&self, m: &Message, max: usize) -> String {
        let plain = text::plain(&m.body, &|id| self.name(id))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if plain.is_empty() {
            return m.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ");
        }
        if plain.chars().count() <= max {
            plain
        } else {
            plain.chars().take(max).collect::<String>() + "…"
        }
    }

    fn signal(&mut self, s: Signal) {
        match s {
            Signal::Online => {
                self.online = true;
                self.catch_up();
            }
            Signal::Offline => self.online = false,
            Signal::Unauthorized => self.effects.push(Effect::SignedOut),
            Signal::Message { room, id, parent } => {
                self.load(Load::Rooms);
                self.load(Load::Activity);
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|t| t.root == id || parent.as_ref() == Some(&t.root))
                {
                    let root = parent.clone().unwrap_or(id.clone());
                    self.load(Load::Thread(root));
                }
                if self.room.as_ref() != Some(&room) {
                    return;
                }
                // A reply changes the count under its first message.
                let changed = parent.unwrap_or(id);
                let list = self.open.get(&room).map_or(&[][..], |o| &o.list);
                let old = list.iter().rev().position(|m| m.id == changed).filter(|i| *i >= PAGE);
                let before = old.map(|i| list[list.len() - 1 - i].seq + 1);
                self.load(Load::Messages(room, before));
            }
            Signal::Room { room } => {
                self.load(Load::Rooms);
                if self.room.as_ref() == Some(&room) {
                    self.load(Load::Room(room));
                }
                if self.view == View::Browse {
                    self.load(Load::AllRooms);
                }
            }
            Signal::Read => self.load(Load::Rooms),
            Signal::Emojis => self.load(Load::Emojis),
            Signal::Ping => {}
        }
    }

    fn written(&mut self, w: Write, done: Written) {
        match (w, done) {
            (Write::Send(_), Written::Message(m)) => {
                self.pending.retain(|p| p.out.id != m.id);
                let list = match &m.parent {
                    None => self.open.get_mut(&m.room).map(|o| &mut o.list),
                    Some(root) => self.thread.as_mut().filter(|t| t.root == *root).map(|t| &mut t.replies),
                };
                if let Some(list) = list.filter(|l| !l.iter().any(|x| x.id == m.id)) {
                    self.rev += 1;
                    list.push(*m);
                    list.sort_by_key(|m| m.seq);
                }
            }
            (Write::Edit(..), Written::Message(m)) => self.change(&m.id.clone(), |old| {
                old.body = m.body.clone();
                old.edited = m.edited;
            }),
            (Write::React(id, ..), Written::Reactions(list)) => self.change(&id, |m| m.reactions = list.clone()),
            (Write::Join(id), _) => {
                self.load(Load::Rooms);
                self.load(Load::Room(id));
                self.load(Load::AllRooms);
            }
            (Write::Leave(id), _) => {
                self.load(Load::Rooms);
                self.load(Load::Room(id));
                self.load(Load::AllRooms);
            }
            (_, Written::Room(id)) => {
                self.load(Load::Rooms);
                self.open_room(&id);
            }
            _ => {}
        }
    }

    fn not_written(&mut self, w: Write, e: ApiError) {
        self.failed(&e);
        match w {
            Write::Send(out) => {
                if let Some(p) = self.pending.iter_mut().find(|p| p.out.id == out.id) {
                    eprintln!("soroi-chat: send: {e:?}");
                    p.failed = Some(e);
                }
            }
            Write::MarkRead(room, seq) => {
                eprintln!("soroi-chat: mark read: {e}");
                if matches!(e, ApiError::Network(_)) {
                    self.unmarked.insert(room, seq);
                }
            }
            _ => {
                if let Write::Edit(id, body, key) = w
                    && let Some(c) = self.composers.get_mut(&key).filter(|c| c.editing.is_none())
                {
                    c.start_editing(id, body);
                }
                // Shows what the server has instead of the change that did not go through.
                self.toast(e.to_string());
                self.refresh();
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering::SeqCst;

    use super::*;
    use crate::backend::Out;
    use crate::demo::{Broken, Demo, Net};

    /// Runs the app's logic against the demo chats until `ok` holds.
    pub fn until(c: &mut Client, what: &str, ok: impl Fn(&Client) -> bool) {
        let ctx = egui::Context::default();
        let start = Instant::now();
        while !ok(c) {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            c.take(&ctx);
            c.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn client() -> Client {
        let worker = Worker::new(&egui::Context::default(), |out| {
            std::sync::Arc::new(Demo::new(move |s| {
                out.send(Msg::Live(s));
            }))
        });
        let mut c = Client::new(worker, None, true, false);
        until(&mut c, "loads", |c| !c.members.is_empty() && c.current().is_some_and(|o| o.fresh()));
        c
    }

    fn room(c: &Client, id: &str) -> Room {
        c.rooms.iter().find(|r| r.id == id).cloned().unwrap()
    }

    #[test]
    fn reads_writes_and_answers() {
        let mut c = client();
        assert_eq!(room(&c, "demo-liis").notices, 1);
        c.open_room("demo-liis");
        until(&mut c, "opening reads the messages", |c| room(c, "demo-liis").notices == 0);
        assert!(
            c.current()
                .unwrap()
                .line
                .is_some_and(|l| c.current().unwrap().list.last().unwrap().seq > l)
        );

        c.composers.entry("demo-liis".into()).or_default().text = "Yes, **both** please".into();
        c.send("demo-liis");
        assert_eq!(c.pending.len(), 1);
        until(&mut c, "the message is sent", |c| c.pending.is_empty());
        assert_eq!(c.current().unwrap().list.last().unwrap().body, "Yes, **both** please");
        c.open_room("demo-general");
        until(&mut c, "the answer counts as unread", |c| room(c, "demo-liis").notices == 1);
    }

    pub fn over(broken: &Arc<Broken>) -> (Client, Out) {
        let mut out = None;
        let worker = Worker::new(&egui::Context::default(), |o| {
            out = Some(o.clone());
            Arc::new(Net::new(
                move |s| {
                    o.send(Msg::Live(s));
                },
                broken.clone(),
            ))
        });
        let mut c = Client::new(worker, None, true, false);
        c.open_room("demo-general");
        until(&mut c, "loads", |c| !c.members.is_empty() && c.current().is_some_and(|o| o.fresh()));
        (c, out.unwrap())
    }

    pub fn write(c: &mut Client, key: &str, text: &str) {
        c.composers.entry(key.into()).or_default().text = text.into();
        c.send(key);
    }

    #[test]
    fn a_load_that_failed_loads_again() {
        let broken = Arc::new(Broken::default());
        broken.fails.store(5, SeqCst);
        over(&broken);
    }

    #[test]
    fn a_message_that_failed_goes_out_while_the_live_connection_stays_up() {
        let broken = Arc::new(Broken::default());
        let (mut c, _out) = over(&broken);
        broken.offline.store(true, SeqCst);
        write(&mut c, "demo-general", "On my way");
        until(&mut c, "the send fails", |c| c.pending.iter().any(|p| p.failed.is_some()));
        broken.offline.store(false, SeqCst);
        until(&mut c, "the message goes out by itself", |c| c.pending.is_empty());
        let sent = c.current().unwrap().list.iter().filter(|m| m.body == "On my way").count();
        assert_eq!(sent, 1);
    }

    #[test]
    fn a_read_mark_that_failed_goes_out_when_the_connection_is_back() {
        let broken = Arc::new(Broken::default());
        let (mut c, out) = over(&broken);
        let unread = |c: &Client| {
            let rooms = c.worker.chat.rooms().unwrap();
            rooms.iter().find(|r| r.id == "demo-liis").unwrap().notices
        };
        broken.marks.store(true, SeqCst);
        c.open_room("demo-liis");
        until(&mut c, "marks the chat read", |c| {
            c.current().is_some_and(|o| o.marked > 0 && o.fresh())
        });
        out.send(Msg::Live(Signal::Offline));
        until(&mut c, "goes offline", |c| !c.online);
        assert_eq!(unread(&c), 1);
        broken.marks.store(false, SeqCst);
        out.send(Msg::Live(Signal::Online));
        until(&mut c, "the server knows it", |c| unread(c) == 0);
    }

    #[test]
    fn older_messages_that_failed_wait_before_the_next_try() {
        let broken = Arc::new(Broken::default());
        let (mut c, _out) = over(&broken);
        c.open.get_mut("demo-general").unwrap().older = Some(1);
        let older = Load::Messages("demo-general".into(), Some(1));
        broken.offline.store(true, SeqCst);
        c.load_older();
        assert!(c.is_loading(&older));
        until(&mut c, "the load fails", |c| !c.is_loading(&older));
        c.load_older();
        assert!(!c.is_loading(&older));
    }

    #[test]
    fn an_edit_that_failed_keeps_its_text() {
        let broken = Arc::new(Broken::default());
        let (mut c, _out) = over(&broken);
        let mine = c.current().unwrap().list.iter().find(|m| m.author == c.me).unwrap().id.clone();
        c.start_edit(&mine);
        broken.offline.store(true, SeqCst);
        write(&mut c, "demo-general", "A long new text");
        until(&mut c, "the text comes back", |c| {
            let comp = &c.composers["demo-general"];
            comp.editing.as_ref() == Some(&mine) && comp.text == "A long new text"
        });
    }

    #[test]
    fn picked_files_go_to_the_channel_they_were_picked_for() {
        let broken = Arc::new(Broken::default());
        let (mut c, out) = over(&broken);
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md");
        // The system dialog is open while the person goes to another channel.
        c.open_room("demo-design");
        out.send(Msg::Picked("demo-general".into(), "demo-general".into(), Ok(vec![path])));
        until(&mut c, "uploads", |_| !broken.uploads.lock().unwrap().is_empty());
        assert_eq!(*broken.uploads.lock().unwrap(), ["demo-general"]);
    }

    #[test]
    fn old_messages_go_from_memory_and_come_back() {
        let mut c = client();
        let page = |from: i64| {
            let m = |seq: i64| Message {
                id: seq.to_string(),
                seq,
                ..Default::default()
            };
            (from..from + 160).map(m).collect::<Vec<_>>()
        };
        c.open_room("demo-general");
        c.open.get_mut("demo-general").unwrap().list = page(1);
        c.forget_above("demo-general", 99);
        assert_eq!(c.current().unwrap().list.len(), 160);
        c.forget_above("demo-general", 120);
        let o = c.current().unwrap();
        assert_eq!((o.list[0].seq, o.older), (71, Some(71)));
        c.open_room("demo-design");
        let o = &c.open["demo-general"];
        assert_eq!((o.list.len(), o.older), (PAGE, Some(111)));
    }

    #[test]
    fn a_channel_is_read_only_after_all_of_it_loaded() {
        let mut c = client();
        c.open_room("demo-liis");
        let page = c.worker.chat.messages("demo-liis", None).unwrap();
        let info = c.worker.chat.room("demo-liis").unwrap();
        // The messages can come before the channel, which knows where the "New" line goes.
        c.loaded(&Load::Messages("demo-liis".into(), None), Loaded::Messages(page));
        c.tick();
        c.set_focus(false);
        assert_eq!(c.current().unwrap().line, None);
        c.set_focus(true);
        c.loaded(&Load::Room("demo-liis".into()), Loaded::Room(info.clone()));
        c.tick();
        let o = c.current().unwrap();
        assert!(o.line == Some(info.last_read) && o.marked > info.last_read);
    }

    #[test]
    fn edits_reacts_and_opens_threads() {
        let mut c = client();
        c.open_room("demo-design");
        until(&mut c, "loads the channel", |c| {
            c.current().is_some_and(|o| o.list.iter().any(|m| m.replies > 0))
        });
        let root = c.current().unwrap().list.iter().find(|m| m.replies > 0).unwrap().id.clone();
        c.open_thread("demo-design", &root);
        until(&mut c, "loads the thread", |c| c.thread.as_ref().unwrap().replies.len() == 3);

        let mine = c.thread.as_ref().unwrap().replies[0].id.clone();
        c.start_edit(&mine);
        c.composers.get_mut(&root).unwrap().text = "@Liis Saar thanks".into();
        c.send(&root);
        until(&mut c, "the server encodes the mention", |c| {
            c.message(&mine).unwrap().body.starts_with("<@")
        });

        c.react(&root, "🎉");
        c.react(&root, "👍");
        until(&mut c, "one reaction goes and one comes", |c| {
            let list = &c.message(&root).unwrap().reactions;
            list.iter()
                .map(|r| (r.emoji.as_str(), r.users.len()))
                .eq([("👍", 1), ("✨", 1), ("🎉", 1)])
        });
    }
}
