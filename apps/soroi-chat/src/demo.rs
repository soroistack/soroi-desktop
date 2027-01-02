//! Made-up chats kept in memory, for `--demo` and the tests. The people in it answer direct messages.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::api::{ApiError, Chat, Hub, Listener, Outgoing, Page, Result};
use crate::live::Signal;
use crate::model::{
    self, Ask, Asks, Attachment, CustomEmoji, Last, Listed, Member, Message, Notice, PERSONAL, Quote, Reaction, Room, RoomInfo, Space,
};

pub const ME: &str = "00000000-0000-4000-8000-000000000001";
pub const WORK: &str = "00000000-0000-4000-8000-0000000000a1";
const HOUSE: &str = "00000000-0000-4000-8000-0000000000a2";
pub const JAAN: &str = "00000000-0000-4000-8000-000000000002";
const LIIS: &str = "00000000-0000-4000-8000-000000000003";
const OSKAR: &str = "00000000-0000-4000-8000-000000000004";
const KADRI: &str = "00000000-0000-4000-8000-000000000005";
pub const TRIIN: &str = "00000000-0000-4000-8000-000000000006";
const KRISTJAN: &str = "00000000-0000-4000-8000-000000000007";
const ANU: &str = "00000000-0000-4000-8000-000000000008";
const PAGE: usize = 50;

struct Row {
    info: RoomInfo,
    is_default: bool,
    members: Vec<&'static str>,
}

#[derive(Default)]
struct State {
    people: Vec<Member>,
    asks: Asks,
    rows: Vec<Row>,
    messages: Vec<Message>,
    /// Who gets a notice for a message, by message id.
    notify: Vec<(String, bool)>,
    files: Vec<(String, Vec<u8>)>,
    /// Uploaded and not sent yet.
    uploads: Vec<Attachment>,
    seq: i64,
}

type Live = Arc<OnceLock<Box<dyn Fn(Signal) + Send + Sync>>>;

pub struct Demo {
    state: Arc<Mutex<State>>,
    live: Live,
}

fn person(id: &str, name: &str, email: &str, color: &str) -> Member {
    Member {
        id: id.into(),
        name: name.into(),
        email: email.into(),
        color: color.into(),
        admin: id == ME,
    }
}

fn work_people() -> Vec<Member> {
    vec![
        person(ME, "Mari Tamm", "mari@northlight.test", "rose"),
        person(JAAN, "Jaan Kask", "jaan@northlight.test", "sky"),
        person(KADRI, "Kadri Mets", "kadri@northlight.test", "amber"),
        person(LIIS, "Liis Saar", "liis@northlight.test", "green"),
        person(OSKAR, "Oskar Lepp", "oskar@northlight.test", "violet"),
    ]
}

impl State {
    /// @Name to <@id>, like the server does on send.
    fn encode(&self, body: &str) -> String {
        self.people.iter().fold(body.trim().to_string(), |out, m| {
            out.replace(&format!("@{}", m.name), &format!("<@{}>", m.id))
        })
    }

    fn room(&mut self, id: &str, name: &str, topic: &str, members: &[&'static str]) {
        let info = RoomInfo {
            id: id.into(),
            name: name.into(),
            topic: topic.into(),
            joined: members.contains(&ME),
            ..Default::default()
        };
        self.rows.push(Row {
            info,
            is_default: name == "general",
            members: members.to_vec(),
        });
    }

    fn direct(&mut self, id: &str, with: &'static str) {
        let info = RoomInfo {
            id: id.into(),
            direct: true,
            joined: true,
            people: vec![with.into()],
            ..Default::default()
        };
        self.rows.push(Row {
            info,
            is_default: false,
            members: vec![ME, with],
        });
    }

    fn group(&mut self, id: &str, name: &str, with: &[&'static str]) {
        self.direct(id, with[0]);
        let row = self.rows.last_mut().expect("the chat made above");
        row.info.name = name.into();
        row.info.people = with.iter().map(|p| p.to_string()).collect();
        row.members = [&[ME], with].concat();
    }

    fn read(&mut self, rooms: &[&str]) {
        for id in rooms {
            let newest = self.messages.iter().filter(|m| m.room == *id).map(|m| m.seq).max().unwrap_or(0);
            if let Ok(r) = self.row(id) {
                r.info.last_read = newest;
            }
        }
    }

    fn row(&mut self, id: &str) -> Result<&mut Row> {
        self.rows
            .iter_mut()
            .find(|r| r.info.id == id)
            .ok_or(ApiError::Server("No such channel.".into()))
    }

    fn add(&mut self, mut m: Message) -> Message {
        self.seq += 1;
        m.seq = self.seq;
        m.body = self.encode(&m.body);
        if m.id.is_empty() {
            m.id = model::new_id();
        }
        let mentioned = m.body.contains(&format!("<@{ME}>"));
        let direct = self.rows.iter().any(|r| r.info.id == m.room && r.info.direct);
        let thread = m.parent.as_ref().is_some_and(|p| {
            self.messages
                .iter()
                .any(|x| x.author == ME && (x.id == *p || x.parent.as_ref() == Some(p)))
        });
        if m.author != ME && (mentioned || direct || thread) {
            self.notify.push((m.id.clone(), mentioned));
        }
        if let Some(root) = m.parent.clone().and_then(|p| self.messages.iter_mut().find(|x| x.id == p)) {
            root.replies += 1;
            root.last_reply_seq = m.seq;
            root.last_reply_at = m.at;
        }
        let seq = m.seq;
        if m.author == ME
            && let Ok(r) = self.row(&m.room)
        {
            r.info.last_read = seq;
            r.info.joined = true;
        }
        self.messages.push(m.clone());
        m
    }

    fn say(&mut self, room: &str, author: &str, minutes_ago: i64, body: &str) -> String {
        let at = model::now_ms() - minutes_ago * 60_000;
        self.add(Message {
            room: room.into(),
            author: author.into(),
            body: body.into(),
            at,
            ..Default::default()
        })
        .id
    }

    fn reply(&mut self, room: &str, root: &str, author: &str, minutes_ago: i64, body: &str) {
        let at = model::now_ms() - minutes_ago * 60_000;
        self.add(Message {
            room: room.into(),
            author: author.into(),
            body: body.into(),
            at,
            parent: Some(root.into()),
            ..Default::default()
        });
    }

    fn last(&mut self) -> &mut Message {
        self.messages.last_mut().expect("a message")
    }

    fn file(&mut self, id: &str, name: &str, kind: &str, bytes: Vec<u8>, size: Option<(u32, u32)>) -> Attachment {
        let f = Attachment {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            size: bytes.len() as u64,
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
        };
        self.files.push((crate::backend::file_path(id), bytes));
        f
    }

    fn personal() -> State {
        let mut s = State {
            people: vec![
                person(ME, "Mari Tamm", "", "rose"),
                person(KRISTJAN, "Kristjan Ots", "", "green"),
                person(TRIIN, "Triin Pärn", "", "amber"),
            ],
            asks: Asks {
                received: vec![Ask {
                    id: "demo-ask".into(),
                    group: None,
                    from: "Priit Lill".into(),
                    email: "priit.lill@kirjad.test".into(),
                    color: "sky".into(),
                }],
                sent: Vec::new(),
            },
            ..Default::default()
        };
        s.direct("demo-kristjan", KRISTJAN);
        s.group("demo-trip", "Saaremaa in July", &[TRIIN, KRISTJAN]);
        s.direct("demo-triin", TRIIN);
        s.say(
            "demo-kristjan",
            KRISTJAN,
            3000,
            "Did you get the spare key back from the neighbour?",
        );
        s.say("demo-kristjan", ME, 2990, "Yes, it is in the blue bowl.");
        s.say("demo-trip", TRIIN, 190, "The 10:35 ferry on 11 July still has room for the car.");
        s.say("demo-trip", KRISTJAN, 186, "Take it. I can drive from Virtsu.");
        let booked = s.say("demo-trip", ME, 180, "Booked, 3 people and a car: 34.20 €");
        s.say("demo-trip", TRIIN, 20, "You are the best! Sent you my part.");
        let quote = s.messages.iter().find(|m| m.id == booked).map(Quote::to);
        s.last().quote = quote;
        s.say("demo-triin", ME, 64, "How was the sailing course?");
        let boat = include_bytes!("../assets/demo-boat.gif").to_vec();
        let boat = s.file("demo-boat", "first-day.gif", "image/gif", boat, Some((360, 220)));
        s.say("demo-triin", TRIIN, 58, "Windy. I drew you the whole first day:");
        s.last().files = vec![boat];
        s.read(&["demo-kristjan", "demo-triin"]);
        s
    }

    fn house() -> State {
        let mut s = State {
            people: vec![
                person(ME, "Mari Tamm", "mari.tamm@kirjad.test", "sky"),
                person(ANU, "Anu Koppel", "anu.koppel@kirjad.test", "violet"),
                person(KRISTJAN, "Kristjan Ots", "kristjan.ots@kirjad.test", "green"),
            ],
            ..Default::default()
        };
        s.room("demo-house", "general", "News of the house.", &[ME, ANU, KRISTJAN]);
        s.room("demo-repairs", "repairs", "What is broken and who fixes it.", &[ME, ANU, KRISTJAN]);
        s.say(
            "demo-house",
            ANU,
            4300,
            "The yard gets cleaned on Saturday from 11:00. Rakes are in the basement.",
        );
        s.say(
            "demo-repairs",
            KRISTJAN,
            1500,
            "The lift company comes on Tuesday between 9 and 12.",
        );
        s.say("demo-repairs", ME, 1490, "Thank you! I can let them in.");
        s.read(&["demo-house", "demo-repairs"]);
        s
    }

    fn work() -> State {
        let mut s = State {
            people: work_people(),
            ..Default::default()
        };
        s.room(
            "demo-general",
            "general",
            "Everyone in the workspace.",
            &[ME, JAAN, KADRI, LIIS, OSKAR],
        );
        s.room(
            "demo-design",
            "design-review",
            "Screens and flows before they ship.",
            &[ME, JAAN, LIIS],
        );
        s.room("demo-releases", "releases", "What goes out and when.", &[ME, JAAN, LIIS, OSKAR]);
        s.room("demo-support", "support", "Questions from customers.", &[ME, KADRI, OSKAR]);
        s.room("demo-lunch", "lunch", "Where and when.", &[JAAN, KADRI, OSKAR]);
        s.direct("demo-liis", LIIS);
        s.direct("demo-jaan", JAAN);
        s.direct("demo-me", ME);

        let day = 24 * 60;
        s.say("demo-releases", JAAN, 2 * day + 30, "Release 2.4 goes out on Thursday. What is in it:\n- the new **trip page**\n- search that keeps up with typing\n- a fix for the date in exports");
        s.last().reactions = vec![Reaction {
            emoji: "🚀".into(),
            users: vec![ME.into(), LIIS.into(), OSKAR.into()],
        }];
        s.say(
            "demo-releases",
            OSKAR,
            2 * day + 12,
            "Migrations ran on a copy of production in 40 seconds:\n```\npnpm db:migrate\n0007_trip_page     ok\n0008_search_index ok\n```",
        );
        s.say(
            "demo-releases",
            ME,
            2 * day + 4,
            "Thanks. @Jaan Kask please post here when it is live.",
        );
        s.say(
            "demo-support",
            KADRI,
            day + 200,
            "Two people asked if they can move a trip to another month. I told them it comes in the next release.",
        );
        s.say(
            "demo-support",
            OSKAR,
            day + 180,
            "It is behind a flag already. I can turn it on for them.",
        );
        s.say("demo-jaan", JAAN, day + 90, "Do you have the numbers for the Thursday call?");
        s.say("demo-jaan", ME, day + 60, "Yes, in the shared sheet. Second tab.");
        s.say("demo-me", ME, 3 * day, "- [ ] ask about the office plants\n- [ ] book the train");

        s.say(
            "demo-design",
            LIIS,
            day + 45,
            "The new trip page is ready for a look: https://preview.northlight.test/trips",
        );
        let shot = include_bytes!("../assets/demo-screenshot.webp").to_vec();
        let size = image::load_from_memory(&shot).ok().map(|i| (i.width(), i.height()));
        let picture = s.file("demo-shot", "trip-page.webp", "image/webp", shot, size);
        let root = s.say(
            "demo-design",
            LIIS,
            day + 41,
            "This is the **trip page**. @Mari Tamm do the balances read right to you?",
        );
        s.last().files = vec![picture];
        s.last().reactions = vec![
            Reaction {
                emoji: "👍".into(),
                users: vec![JAAN.into(), ME.into()],
            },
            Reaction {
                emoji: "✨".into(),
                users: vec![JAAN.into()],
            },
        ];
        s.reply(
            "demo-design",
            &root,
            ME,
            day + 30,
            "Looks clean. I would put _who pays whom_ on top.",
        );
        s.reply(
            "demo-design",
            &root,
            JAAN,
            day + 26,
            "Agree. `balance` should also round per person, like the export.",
        );
        let notes = b"# Review notes\n\n- Settle up goes on top\n- Round per person, like the export\n- Shorter button texts\n".to_vec();
        let notes = s.file("demo-notes", "review-notes.md", "text/markdown", notes, None);
        s.say(
            "demo-design",
            LIIS,
            95,
            "I wrote down what we agreed on. The short version:\n1. Settle up goes on top\n2. Round per person\n3. Shorter button texts",
        );
        s.last().files = vec![notes];
        s.say(
            "demo-design",
            JAAN,
            92,
            "> Shorter button texts\nYes please. \"Record a payment between two people\" is ~~a button~~ a novel 😅",
        );
        s.last().reactions = vec![Reaction {
            emoji: "😂".into(),
            users: vec![LIIS.into(), ME.into()],
        }];
        s.say("demo-design", ME, 88, "Then it is just **Record payment**. Ship it :northlight:");

        s.say("demo-general", ME, day + 300, "Morning all. Planning is at 10:00 as usual.");
        s.say(
            "demo-general",
            JAAN,
            day + 297,
            "I will be 5 minutes late, the train is slow today.",
        );
        s.say("demo-general", LIIS, day + 296, "Same room as last week?");
        s.say("demo-general", ME, day + 294, "Yes, the small one. Coffee is on me ☕");
        s.read(&[
            "demo-general",
            "demo-design",
            "demo-releases",
            "demo-support",
            "demo-jaan",
            "demo-me",
        ]);
        // Not read yet.
        s.say("demo-general", KADRI, 26, "Lunch at 12:30? The Thai place opened again 🍜");
        s.say("demo-general", OSKAR, 24, "I'm in.");
        s.reply("demo-design", &root, LIIS, 14, "Done both, and updated the preview.");
        s.say("demo-liis", ME, 50, "Can you send me the logo files for the client deck?");
        s.say(
            "demo-liis",
            LIIS,
            11,
            "Sure, they are in Files under **Brand**. Do you need the dark ones too?",
        );
        s
    }
}

impl Demo {
    fn new(state: State) -> Demo {
        Demo {
            state: Arc::new(Mutex::new(state)),
            live: Live::default(),
        }
    }

    #[cfg(test)]
    pub fn work() -> Demo {
        Demo::new(State::work())
    }

    pub fn listen(&self, live: impl Fn(Signal) + Send + Sync + 'static) {
        let _ = self.live.set(Box::new(live));
    }

    fn signal(&self, s: Signal) {
        if let Some(live) = self.live.get() {
            live(s);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change<T>(&self, id: &str, f: impl FnOnce(&mut Message) -> T) -> Result<(T, Message)> {
        let mut s = self.state();
        let m = s
            .messages
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(ApiError::Server("No such message.".into()))?;
        let t = f(m);
        let m = m.clone();
        drop(s);
        self.signal(Signal::Message {
            room: m.room.clone(),
            id: m.id.clone(),
            parent: m.parent.clone(),
        });
        Ok((t, m))
    }

    /// The other person of a direct message answers after a moment.
    fn write_back(&self, m: &Message) {
        let with = self
            .state()
            .row(&m.room)
            .ok()
            .filter(|r| r.info.direct && r.info.people.len() == 1)
            .map(|r| r.info.people[0].clone());
        let Some(author) = with.filter(|p| p != ME) else { return };
        let (state, live, room, parent) = (self.state.clone(), self.live.clone(), m.room.clone(), m.parent.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1800));
            let body = "Got it, thanks! I will answer properly after the call.";
            let new = Message {
                room,
                author,
                parent,
                body: body.into(),
                at: model::now_ms(),
                ..Default::default()
            };
            let m = state.lock().unwrap_or_else(|e| e.into_inner()).add(new);
            if let Some(live) = live.get() {
                live(Signal::Message {
                    room: m.room,
                    id: m.id,
                    parent: m.parent,
                });
            }
        });
    }
}

pub struct DemoHub(Vec<(Space, Arc<Demo>)>);

impl DemoHub {
    pub fn new() -> DemoHub {
        let space = |id: &str, name: &str, state: State| {
            let space = Space {
                id: id.into(),
                name: name.into(),
                unread: 0,
            };
            (space, Arc::new(Demo::new(state)))
        };
        DemoHub(vec![
            space(PERSONAL, "Personal", State::personal()),
            space(WORK, "Northlight", State::work()),
            space(HOUSE, "Sepapaja 7", State::house()),
        ])
    }

    fn demo(&self, space: &str) -> Arc<Demo> {
        let found = self.0.iter().find(|(s, _)| s.id == space);
        found.map_or(&self.0[0].1, |(_, demo)| demo).clone()
    }

    #[cfg(test)]
    pub fn say(&self, space: &str, room: &str, author: &str, body: &str) {
        self.demo(space).state().say(room, author, 0, body);
    }
}

impl Hub for DemoHub {
    fn spaces(&self) -> Result<Vec<Space>> {
        let mut list = Vec::new();
        for (space, demo) in &self.0 {
            let rooms = demo.rooms()?;
            list.push(Space {
                unread: (rooms.iter().filter(|r| r.unread).count() + demo.asks()?.received.len()) as u32,
                ..space.clone()
            });
        }
        Ok(list)
    }

    fn chat(&self, space: &str) -> Arc<dyn Chat> {
        self.demo(space)
    }

    fn listen(&self, out: Listener) {
        let out = Arc::new(out);
        for (space, demo) in &self.0 {
            let (out, id) = (out.clone(), space.id.clone());
            demo.listen(move |s| {
                out(Some(id.clone()), s);
            });
        }
    }
}

impl Chat for Demo {
    fn rooms(&self) -> Result<Vec<Room>> {
        let s = self.state();
        let mut rooms: Vec<(i64, Room)> = s
            .rows
            .iter()
            .filter(|r| r.info.joined && !r.info.archived)
            .map(|r| {
                let new = |m: &&Message| m.room == r.info.id && !m.deleted && m.seq > r.info.last_read && m.author != ME;
                let notices = s
                    .messages
                    .iter()
                    .filter(new)
                    .filter(|m| s.notify.iter().any(|(id, _)| *id == m.id))
                    .count() as u32;
                let newest = s.messages.iter().filter(|m| m.room == r.info.id && !m.deleted).max_by_key(|m| m.at);
                let last = newest.map_or(0, |m| m.at);
                let room = Room {
                    id: r.info.id.clone(),
                    direct: r.info.direct,
                    name: r.info.name.clone(),
                    unread: notices > 0 || s.messages.iter().filter(new).any(|m| m.parent.is_none()),
                    notices,
                    people: r.info.people.clone(),
                    last: newest.map(|m| Last {
                        author: m.author.clone(),
                        body: m.body.clone(),
                        file: m.file_names(),
                        at: m.at,
                    }),
                };
                (last, room)
            })
            .collect();
        rooms.sort_by(|(a, x), (b, y)| {
            (x.direct, if x.direct { -a } else { 0 }, &x.name).cmp(&(y.direct, if y.direct { -b } else { 0 }, &y.name))
        });
        Ok(rooms.into_iter().map(|(_, r)| r).collect())
    }

    fn room(&self, id: &str) -> Result<RoomInfo> {
        Ok(self.state().row(id)?.info.clone())
    }

    fn all_rooms(&self) -> Result<Vec<Listed>> {
        let mut list: Vec<Listed> = self
            .state()
            .rows
            .iter()
            .filter(|r| !r.info.direct)
            .map(|r| Listed {
                id: r.info.id.clone(),
                name: r.info.name.clone(),
                topic: r.info.topic.clone(),
                archived: r.info.archived,
                is_default: r.is_default,
                joined: r.info.joined,
                members: (r.members.iter().filter(|m| **m != ME).count() + usize::from(r.info.joined)) as u32,
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    fn members(&self) -> Result<Vec<Member>> {
        Ok(self.state().people.clone())
    }

    fn emojis(&self) -> Result<Vec<CustomEmoji>> {
        Ok(vec![CustomEmoji {
            id: "demo-emoji".into(),
            name: "northlight".into(),
        }])
    }

    fn messages(&self, room: &str, before: Option<i64>) -> Result<Page> {
        let s = self.state();
        let all: Vec<&Message> = s
            .messages
            .iter()
            .filter(|m| m.room == room && m.parent.is_none() && (!m.deleted || m.replies > 0) && before.is_none_or(|b| m.seq < b))
            .collect();
        let page: Vec<Message> = all[all.len().saturating_sub(PAGE)..].iter().map(|m| (*m).clone()).collect();
        let older = (all.len() > PAGE).then(|| page[0].seq);
        Ok((page, older))
    }

    fn thread(&self, root: &str) -> Result<(Message, Vec<Message>)> {
        let s = self.state();
        let first = s
            .messages
            .iter()
            .find(|m| m.id == root)
            .cloned()
            .ok_or(ApiError::Server("No such thread.".into()))?;
        Ok((
            first,
            s.messages
                .iter()
                .filter(|m| m.parent.as_deref() == Some(root) && !m.deleted)
                .cloned()
                .collect(),
        ))
    }

    fn activity(&self) -> Result<Vec<Notice>> {
        let s = self.state();
        Ok(s.messages
            .iter()
            .rev()
            .filter(|m| !m.deleted)
            .filter_map(|m| {
                let (_, mentioned) = s.notify.iter().find(|(id, _)| *id == m.id)?;
                let info = &s.rows.iter().find(|r| r.info.id == m.room)?.info;
                Some(Notice {
                    message: m.clone(),
                    mentioned: *mentioned,
                    direct: info.direct,
                    room_name: info.name.clone(),
                })
            })
            .collect())
    }

    fn send(&self, out: &Outgoing) -> Result<Message> {
        let m = {
            let mut s = self.state();
            let files = out
                .files
                .iter()
                .filter_map(|id| s.uploads.iter().find(|f| f.id == *id).cloned())
                .collect();
            let quote = out
                .quote
                .as_ref()
                .and_then(|id| s.messages.iter().find(|m| m.id == *id))
                .map(Quote::to);
            s.add(Message {
                quote,
                id: out.id.clone(),
                room: out.room.clone(),
                parent: out.parent.clone(),
                author: ME.into(),
                body: out.body.clone(),
                at: model::now_ms(),
                files,
                ..Default::default()
            })
        };
        self.signal(Signal::Message {
            room: m.room.clone(),
            id: m.id.clone(),
            parent: m.parent.clone(),
        });
        self.write_back(&m);
        Ok(m)
    }

    fn edit(&self, id: &str, body: &str) -> Result<Message> {
        let body = self.state().encode(body);
        self.change(id, |m| {
            m.body = body;
            m.edited = true;
        })
        .map(|(_, m)| m)
    }

    fn delete(&self, id: &str) -> Result<()> {
        let (_, gone) = self.change(id, |m| {
            m.deleted = true;
            m.body.clear();
            m.files.clear();
            m.reactions.clear();
        })?;
        if let Some(p) = gone.parent {
            self.change(&p, |root| root.replies = root.replies.saturating_sub(1))?;
        }
        Ok(())
    }

    fn react(&self, message: &str, emoji: &str, on: bool) -> Result<Vec<Reaction>> {
        self.change(message, |m| model::react(&mut m.reactions, ME, emoji, on))
            .map(|(_, m)| m.reactions)
    }

    fn mark_read(&self, room: &str, seq: i64) -> Result<()> {
        let mut s = self.state();
        let r = s.row(room)?;
        r.info.last_read = r.info.last_read.max(seq);
        drop(s);
        self.signal(Signal::Read);
        Ok(())
    }

    fn create_room(&self, name: &str, topic: &str) -> Result<String> {
        let name = name.trim().trim_start_matches('#').to_lowercase().replace(' ', "-");
        if name.is_empty() {
            return Err(ApiError::Server("Give the channel a name with letters or numbers.".into()));
        }
        let mut s = self.state();
        if s.rows.iter().any(|r| r.info.name == name) {
            return Err(ApiError::Server(format!("#{name} exists already.")));
        }
        let id = format!("demo-{}", model::new_id());
        s.room(&id, &name, topic, &[ME]);
        Ok(id)
    }

    fn join(&self, room: &str) -> Result<()> {
        self.state().row(room)?.info.joined = true;
        Ok(())
    }

    fn leave(&self, room: &str) -> Result<()> {
        self.state().row(room)?.info.joined = false;
        Ok(())
    }

    fn open_direct(&self, user: &str) -> Result<String> {
        let mut s = self.state();
        if let Some(r) = s.rows.iter().find(|r| r.info.direct && r.info.people[0] == user) {
            return Ok(r.info.id.clone());
        }
        let who = [JAAN, KADRI, LIIS, OSKAR]
            .into_iter()
            .find(|p| *p == user)
            .ok_or(ApiError::Server("No such person.".into()))?;
        let id = format!("demo-{who}");
        s.direct(&id, who);
        Ok(id)
    }

    fn upload(&self, _room: &str, name: &str, bytes: &[u8], size: Option<(u32, u32)>) -> Result<Attachment> {
        let id = format!("demo-{}", model::new_id());
        let mut s = self.state();
        let f = s.file(&id, name, crate::files::mime(name), bytes.to_vec(), size);
        s.uploads.push(f.clone());
        Ok(f)
    }

    fn asks(&self) -> Result<Asks> {
        Ok(self.state().asks.clone())
    }

    fn ask(&self, email: &str) -> Result<Option<String>> {
        if !email.contains('@') {
            return Err(ApiError::Server("This is not an e-mail address.".into()));
        }
        self.state().asks.sent.push((model::new_id(), email.into()));
        Ok(None)
    }

    fn withdraw(&self, id: &str) -> Result<()> {
        self.state().asks.sent.retain(|(sent, _)| sent != id);
        Ok(())
    }

    fn answer(&self, ask: &Ask, yes: bool) -> Result<Option<String>> {
        let mut s = self.state();
        s.asks.received.retain(|a| a.id != ask.id);
        if yes {
            s.people.push(person(JAAN, &ask.from, "", &ask.color));
            s.direct("demo-asked", JAAN);
        }
        drop(s);
        self.signal(Signal::Room { room: String::new() });
        Ok(yes.then(|| "demo-asked".into()))
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        if path == crate::backend::emoji_path("demo-emoji") {
            return Ok(include_bytes!("../assets/icons/soroi-chat-64.png").to_vec());
        }
        let s = self.state();
        s.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, b)| b.clone())
            .ok_or(ApiError::Server("The demo has no such file.".into()))
    }
}

/// The demo chats behind a connection that can break, for tests.
#[cfg(test)]
pub struct Net {
    pub demo: Demo,
    pub broken: Arc<Broken>,
}

#[cfg(test)]
#[derive(Default)]
pub struct Broken {
    pub offline: std::sync::atomic::AtomicBool,
    /// Only the read marks fail.
    pub marks: std::sync::atomic::AtomicBool,
    /// This many calls fail, and then it works again.
    pub fails: std::sync::atomic::AtomicUsize,
    /// The channel of each upload.
    pub uploads: Mutex<Vec<String>>,
}

#[cfg(test)]
impl Net {
    pub fn new(broken: Arc<Broken>) -> Net {
        Net {
            demo: Demo::work(),
            broken,
        }
    }

    fn up(&self) -> Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        let fails = self.broken.fails.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok();
        if fails || self.broken.offline.load(SeqCst) {
            return Err(ApiError::Network("broken".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
macro_rules! through {
    ($($name:ident($($arg:ident: $t:ty),*) -> $r:ty;)*) => {
        $(fn $name(&self, $($arg: $t),*) -> Result<$r> {
            self.up()?;
            self.demo.$name($($arg),*)
        })*
    };
}

#[cfg(test)]
impl Chat for Net {
    through! {
        rooms() -> Vec<Room>;
        room(id: &str) -> RoomInfo;
        all_rooms() -> Vec<Listed>;
        members() -> Vec<Member>;
        emojis() -> Vec<CustomEmoji>;
        messages(room: &str, before: Option<i64>) -> Page;
        thread(root: &str) -> (Message, Vec<Message>);
        activity() -> Vec<Notice>;
        send(out: &Outgoing) -> Message;
        edit(id: &str, body: &str) -> Message;
        delete(id: &str) -> ();
        react(message: &str, emoji: &str, on: bool) -> Vec<Reaction>;
        create_room(name: &str, topic: &str) -> String;
        join(room: &str) -> ();
        leave(room: &str) -> ();
        open_direct(user: &str) -> String;
        bytes(path: &str) -> Vec<u8>;
        asks() -> Asks;
        ask(email: &str) -> Option<String>;
        withdraw(id: &str) -> ();
        answer(ask: &Ask, yes: bool) -> Option<String>;
    }

    fn mark_read(&self, room: &str, seq: i64) -> Result<()> {
        self.up()?;
        if self.broken.marks.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ApiError::Network("broken".into()));
        }
        self.demo.mark_read(room, seq)
    }

    fn upload(&self, room: &str, name: &str, bytes: &[u8], size: Option<(u32, u32)>) -> Result<Attachment> {
        self.up()?;
        self.broken.uploads.lock().unwrap().push(room.into());
        self.demo.upload(room, name, bytes, size)
    }
}
