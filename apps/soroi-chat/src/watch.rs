use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use crate::api::{ApiError, Hub, Result};
use crate::live::Signal;
use crate::model::{Member, Notice, Space};
use crate::notify::{Note, Target};
use crate::text;

const AGAIN: Duration = Duration::from_secs(5);
const TOGETHER: Duration = Duration::from_millis(200);
const MOST: usize = 3;

pub enum Event {
    Signal(Option<String>, Signal),
    Spaces(Result<Vec<Space>>),
    Notes(Vec<(Note, Target)>),
}

pub fn spawn(hub: Arc<dyn Hub>, me: String, out: impl Fn(Event) -> bool + Send + Sync + 'static) {
    let out = Arc::new(out);
    let (tx, rx) = channel();
    let pass = out.clone();
    hub.listen(Box::new(move |space, signal| {
        let _ = tx.send((space.clone(), signal.clone()));
        pass(Event::Signal(space, signal))
    }));
    std::thread::spawn(move || {
        let mut news = News::new(hub, me);
        let mut wait = Some(Duration::ZERO);
        loop {
            let first = match wait {
                Some(wait) => rx.recv_timeout(wait),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match first {
                Ok((space, signal)) => {
                    let mut due = news.hear(space, &signal);
                    while let Ok((space, signal)) = rx.recv_timeout(TOGETHER) {
                        due |= news.hear(space, &signal);
                    }
                    if !due {
                        continue;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let (events, done) = news.look();
            wait = (!done).then_some(AGAIN);
            if !events.into_iter().all(|e| out(e)) {
                return;
            }
        }
    });
}

struct News {
    hub: Arc<dyn Hub>,
    me: String,
    spaces: Vec<Space>,
    known: HashMap<String, i64>,
    members: HashMap<String, Vec<Member>>,
    changed: BTreeSet<String>,
}

impl News {
    fn new(hub: Arc<dyn Hub>, me: String) -> News {
        News {
            hub,
            me,
            spaces: Vec::new(),
            known: HashMap::new(),
            members: HashMap::new(),
            changed: BTreeSet::new(),
        }
    }

    fn hear(&mut self, space: Option<String>, signal: &Signal) -> bool {
        match (signal, space) {
            (Signal::Online, _) => {
                self.known.keys().for_each(|id| {
                    self.changed.insert(id.clone());
                });
                true
            }
            (Signal::Message { .. }, Some(space)) => {
                self.changed.insert(space);
                true
            }
            (Signal::Read | Signal::Room { .. }, _) => true,
            _ => false,
        }
    }

    fn look(&mut self) -> (Vec<Event>, bool) {
        match self.hub.spaces() {
            Ok(list) => self.spaces = list,
            Err(e) => {
                let done = matches!(e, ApiError::Unauthorized);
                return (vec![Event::Spaces(Err(e))], done);
            }
        }
        let mut events = vec![Event::Spaces(Ok(self.spaces.clone()))];
        let mut done = true;
        for space in self.spaces.clone() {
            if !self.changed.contains(&space.id) && self.known.contains_key(&space.id) {
                continue;
            }
            match self.news_of(&space) {
                Ok(notes) => {
                    self.changed.remove(&space.id);
                    if !notes.is_empty() {
                        events.push(Event::Notes(notes));
                    }
                }
                Err(ApiError::Network(_)) => done = false,
                Err(e) => {
                    self.changed.remove(&space.id);
                    eprintln!("soroi-chat: news of {}: {e}", space.name);
                }
            }
        }
        (events, done)
    }

    fn news_of(&mut self, space: &Space) -> Result<Vec<(Note, Target)>> {
        let chat = self.hub.chat(&space.id);
        let list = chat.activity()?;
        let newest = list.iter().map(|n| n.message.seq).max().unwrap_or(0);
        let Some(known) = self.known.get(&space.id).copied() else {
            self.known.insert(space.id.clone(), newest);
            return Ok(Vec::new());
        };
        let new: Vec<&Notice> = list
            .iter()
            .filter(|n| {
                let waits = space.unread > 0 || n.message.parent.is_some();
                n.message.seq > known && (n.mentioned || n.direct) && n.message.author != self.me && waits
            })
            .collect();
        let people = self.members.entry(space.id.clone()).or_default();
        let named = |id: &str| people.iter().any(|m| m.id == id);
        if new.iter().any(|n| n.message.bot.is_none() && !named(&n.message.author)) {
            *people = chat.members()?;
        }
        self.known.insert(space.id.clone(), newest.max(known));
        let several = self.spaces.len() > 1 && !space.personal();
        let name_of = |id: &str| {
            people
                .iter()
                .find(|m| m.id == id)
                .map_or("Someone".into(), |m| m.shown().to_string())
        };
        let mut notes: Vec<(Note, Target)> = new.iter().take(MOST).map(|n| note(n, space, several, &name_of)).collect();
        if new.len() > MOST {
            let mut more = note(new[MOST], space, several, &name_of);
            more.0.title = format!("{} more messages for you", new.len() - MOST);
            more.0.body = format!("They are in {}.", space.name);
            notes.push(more);
        }
        Ok(notes)
    }
}

fn note(n: &Notice, space: &Space, several: bool, name_of: &dyn Fn(&str) -> String) -> (Note, Target) {
    let m = &n.message;
    let who = m.bot.clone().unwrap_or_else(|| name_of(&m.author));
    let place = match (n.direct, n.room_name.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!(" in {}", n.room_name),
        (false, _) => format!(" in #{}", n.room_name),
    };
    let space_name = if several { format!(", {}", space.name) } else { String::new() };
    let note = Note {
        app: "Chat",
        icon: "soroi-chat",
        title: format!("{who}{place}{space_name}"),
        body: text::preview(&m.body, &m.file_names(), 200, name_of),
        actions: vec![("default", "Open")],
    };
    let target = Target {
        space: space.id.clone(),
        room: m.room.clone(),
        thread: m.parent.clone(),
    };
    (note, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{self, DemoHub};
    use crate::model::PERSONAL;

    fn titles(news: &mut News) -> Vec<String> {
        let (events, done) = news.look();
        assert!(done);
        let notes = events.into_iter().filter_map(|e| match e {
            Event::Notes(list) => Some(list),
            _ => None,
        });
        notes.flatten().map(|(n, _)| n.title).collect()
    }

    #[test]
    fn only_new_messages_for_the_person_give_notes() {
        let hub = Arc::new(DemoHub::new());
        let mut news = News::new(hub.clone(), demo::ME.into());
        assert!(titles(&mut news).is_empty(), "messages from before the start are old");

        hub.say(demo::WORK, "demo-general", demo::JAAN, "Just a remark");
        hub.say(demo::WORK, "demo-general", demo::JAAN, "@Mari Tamm look at this");
        hub.say(PERSONAL, "demo-trip", demo::TRIIN, "Who brings the tent?");
        for space in [demo::WORK, PERSONAL] {
            let message = Signal::Message {
                room: String::new(),
                id: String::new(),
                parent: None,
            };
            assert!(news.hear(Some(space.into()), &message));
        }
        assert_eq!(
            titles(&mut news),
            ["Triin Pärn in Saaremaa in July", "Jaan Kask in #general, Northlight"]
        );
        news.hear(None, &Signal::Online);
        assert!(titles(&mut news).is_empty(), "a new connection repeats nothing");
    }
}
