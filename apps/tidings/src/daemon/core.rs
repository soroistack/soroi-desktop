//! What is on screen and what waits. No D-Bus and no Wayland here, so the tests can drive it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::icon::Icon;
use crate::model::{Note, Rule, Urgency};

/// More popups than this wait behind a "+N more" label. Their timers stand still.
pub const VISIBLE: usize = 5;

/// Why a notification closed, with the numbers from the notification spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
    Undefined = 4,
}

/// A signal the D-Bus side must send to the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Closed(u32, Reason),
    Action(u32, String),
}

/// A `Notify` call with its hints read out.
#[derive(Clone, Debug, Default)]
pub struct Incoming {
    pub app: String,
    pub summary: String,
    pub body: String,
    pub icon: Option<Arc<Icon>>,
    pub icon_name: String,
    /// Key and label pairs.
    pub actions: Vec<(String, String)>,
    pub urgency: Option<Urgency>,
    pub category: String,
    pub value: Option<i32>,
    pub tag: String,
    pub transient: bool,
    pub resident: bool,
    /// A volume or brightness display. It has a popup and no history.
    pub osd: bool,
    pub replaces: u32,
    /// Milliseconds. 0 stays until closed, below 0 lets Tidings choose.
    pub expire: i32,
}

#[derive(Clone, Debug)]
pub struct Popup {
    pub id: u32,
    pub note: Note,
    pub icon: Option<Arc<Icon>>,
    pub actions: Vec<(String, String)>,
    pub value: Option<i32>,
    pub resident: bool,
    /// Grows with each replacement, so the painter knows its cached card is old.
    pub version: u32,
    /// Time left on screen. `None` stays until closed.
    pub left: Option<Duration>,
}

impl Popup {
    pub fn default_action(&self) -> Option<&str> {
        self.actions.iter().map(|(k, _)| k.as_str()).find(|k| *k == "default")
    }

    /// The actions that get a button. A click on the card runs the default one.
    pub fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(k, l)| k != "default" && !l.trim().is_empty())
    }
}

#[derive(Default)]
pub struct Core {
    /// Newest first.
    pub popups: Vec<Popup>,
    /// Held back by do not disturb, oldest first.
    pub waiting: Vec<Popup>,
    pub paused: bool,
    pub out: Vec<Out>,
    hover: bool,
    last_id: u32,
    ticked: Option<Instant>,
}

pub fn time_on_screen(expire: i32, urgency: Urgency) -> Option<Duration> {
    match expire {
        0 => None,
        1.. => Some(Duration::from_millis(expire as u64)),
        _ => match urgency {
            Urgency::Low => Some(Duration::from_secs(5)),
            Urgency::Normal => Some(Duration::from_secs(8)),
            Urgency::Critical => None,
        },
    }
}

impl Core {
    fn new_id(&mut self) -> u32 {
        loop {
            self.last_id = self.last_id.wrapping_add(1).max(1);
            let id = self.last_id;
            if !self.popups.iter().chain(&self.waiting).any(|p| p.id == id) {
                return id;
            }
        }
    }

    /// Takes a notification in. Returns its ID and the note to save, if the history keeps it.
    pub fn notify(&mut self, n: Incoming, rule: Rule, now: Instant, at_ms: i64) -> (u32, Option<Note>) {
        self.tick(now);
        let same = |p: &Popup| {
            (n.replaces != 0 && p.id == n.replaces)
                || (!n.tag.is_empty() && p.note.stack_tag == n.tag && p.note.app == n.app)
        };
        let old =
            self.popups.iter().chain(&self.waiting).find(|p| same(p)).map(|p| (p.id, p.note.key.clone(), p.version));
        let id = match &old {
            Some((id, ..)) => *id,
            None if n.replaces != 0 => n.replaces,
            None => self.new_id(),
        };
        if rule == Rule::Block {
            self.take(id);
            self.out.push(Out::Closed(id, Reason::Undefined));
            return (id, None);
        }
        let urgency = n.urgency.unwrap_or(Urgency::Normal);
        let note = Note {
            key: old.as_ref().map_or_else(|| format!("{at_ms}-{id}"), |(_, k, _)| k.clone()),
            id,
            app: n.app,
            summary: n.summary,
            body: n.body,
            urgency,
            category: n.category,
            icon: n.icon_name,
            stack_tag: n.tag,
            urls: String::new(),
            at: at_ms / 1000,
        };
        let save = (!n.transient && !n.osd).then(|| note.clone());
        if rule == Rule::Silent {
            self.take(id);
            self.out.push(Out::Closed(id, Reason::Expired));
            return (id, save);
        }
        let popup = Popup {
            id,
            note,
            icon: n.icon,
            actions: n.actions,
            value: n.value,
            resident: n.resident,
            version: old.map_or(0, |(_, _, v)| v + 1),
            left: time_on_screen(n.expire, urgency),
        };
        let hold = self.paused && urgency != Urgency::Critical;
        if hold && n.osd {
            // Nobody wants an old volume display later.
            self.out.push(Out::Closed(id, Reason::Expired));
            return (id, save);
        }
        let list = if hold { &mut self.waiting } else { &mut self.popups };
        match list.iter_mut().find(|p| p.id == id) {
            Some(slot) => *slot = popup,
            None => {
                self.take(id);
                if hold { self.waiting.push(popup) } else { self.popups.insert(0, popup) }
            }
        }
        (id, save)
    }

    /// Puts a note from the history on screen again, also during do not disturb.
    pub fn show_again(&mut self, note: Note, icon: Option<Arc<Icon>>, now: Instant) {
        self.tick(now);
        self.popups.retain(|p| p.note.key != note.key);
        let id = self.new_id();
        let left = time_on_screen(-1, note.urgency);
        let popup = Popup { id, note, icon, actions: Vec::new(), value: None, resident: false, version: 0, left };
        self.popups.insert(0, popup);
    }

    fn take(&mut self, id: u32) -> bool {
        let before = self.popups.len() + self.waiting.len();
        self.popups.retain(|p| p.id != id);
        self.waiting.retain(|p| p.id != id);
        before != self.popups.len() + self.waiting.len()
    }

    pub fn close(&mut self, id: u32, why: Reason, now: Instant) -> bool {
        self.tick(now);
        let found = self.take(id);
        if found {
            self.out.push(Out::Closed(id, why));
        }
        found
    }

    pub fn close_all(&mut self, now: Instant) {
        self.tick(now);
        for p in self.popups.drain(..) {
            self.out.push(Out::Closed(p.id, Reason::Dismissed));
        }
    }

    pub fn invoke(&mut self, id: u32, key: &str, now: Instant) {
        let Some(p) = self.popups.iter().find(|p| p.id == id) else { return };
        let resident = p.resident;
        self.out.push(Out::Action(id, key.to_string()));
        if !resident {
            self.close(id, Reason::Dismissed, now);
        }
    }

    /// Turning it on holds back what is on screen, except critical popups. Turning it off shows the newest ones that
    /// waited. The rest stay in the history only, so a long pause does not end in a flood.
    pub fn set_paused(&mut self, on: bool, now: Instant) {
        self.tick(now);
        if on == self.paused {
            return;
        }
        self.paused = on;
        if on {
            let (keep, hold): (Vec<_>, Vec<_>) =
                self.popups.drain(..).partition(|p| p.note.urgency == Urgency::Critical);
            self.popups = keep;
            self.waiting.extend(hold.into_iter().rev());
        } else {
            let mut held = std::mem::take(&mut self.waiting);
            let show = held.split_off(held.len().saturating_sub(VISIBLE));
            self.out.extend(held.into_iter().map(|p| Out::Closed(p.id, Reason::Expired)));
            for p in show {
                self.popups.insert(0, p);
            }
        }
    }

    /// Timers stand still while the pointer is on a popup.
    pub fn set_hover(&mut self, on: bool, now: Instant) {
        self.tick(now);
        self.hover = on;
    }

    /// Takes the passed time off the visible popups and closes the ones that ran out.
    pub fn tick(&mut self, now: Instant) {
        let dt = self.ticked.map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        self.ticked = Some(now);
        if self.hover {
            return;
        }
        let mut over = Vec::new();
        for p in self.popups.iter_mut().take(VISIBLE) {
            if let Some(left) = &mut p.left {
                *left = left.saturating_sub(dt);
                if left.is_zero() {
                    over.push(p.id);
                }
            }
        }
        for id in over {
            self.take(id);
            self.out.push(Out::Closed(id, Reason::Expired));
        }
    }

    /// How long until the next popup runs out.
    pub fn next_wake(&self) -> Option<Duration> {
        if self.hover {
            return None;
        }
        self.popups.iter().take(VISIBLE).filter_map(|p| p.left).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inc(app: &str, summary: &str) -> Incoming {
        Incoming { app: app.into(), summary: summary.into(), expire: -1, ..Incoming::default() }
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn popups_expire_by_urgency() {
        let (mut c, t) = (Core::default(), Instant::now());
        c.notify(inc("A", "normal"), Rule::Show, t, 1000);
        c.notify(Incoming { urgency: Some(Urgency::Critical), ..inc("A", "critical") }, Rule::Show, t, 1000);
        assert_eq!(c.next_wake(), Some(secs(8)));
        c.tick(t + secs(9));
        assert_eq!(c.popups.len(), 1);
        assert_eq!(c.popups[0].note.summary, "critical");
        assert_eq!(c.out, vec![Out::Closed(1, Reason::Expired)]);
        assert_eq!(c.next_wake(), None);
    }

    #[test]
    fn hover_stops_the_timers() {
        let (mut c, t) = (Core::default(), Instant::now());
        c.notify(inc("A", "x"), Rule::Show, t, 0);
        c.set_hover(true, t + secs(1));
        c.tick(t + secs(60));
        assert_eq!(c.popups.len(), 1);
        c.set_hover(false, t + secs(60));
        c.tick(t + secs(66));
        assert_eq!(c.popups.len(), 1);
        c.tick(t + secs(68));
        assert!(c.popups.is_empty());
    }

    #[test]
    fn replacing_keeps_the_id_and_the_history_key() {
        let (mut c, t) = (Core::default(), Instant::now());
        let (id, a) = c.notify(inc("A", "one"), Rule::Show, t, 5000);
        let (id2, b) = c.notify(Incoming { replaces: id, ..inc("A", "two") }, Rule::Show, t, 9000);
        assert_eq!(id, id2);
        assert_eq!(c.popups.len(), 1);
        assert_eq!(c.popups[0].version, 1);
        assert_eq!(a.unwrap().key, b.as_ref().unwrap().key);
        // The popup is gone, so the same ID now starts a new history entry.
        c.close(id, Reason::Dismissed, t);
        let (id3, d) = c.notify(Incoming { replaces: id, ..inc("A", "three") }, Rule::Show, t, 12_000);
        assert_eq!(id3, id);
        assert_ne!(d.unwrap().key, b.unwrap().key);
    }

    #[test]
    fn stack_tags_replace_within_one_app() {
        let (mut c, t) = (Core::default(), Instant::now());
        let tagged = |app: &str| Incoming { tag: "vol".into(), ..inc(app, "50%") };
        let (a, _) = c.notify(tagged("A"), Rule::Show, t, 0);
        let (b, _) = c.notify(tagged("A"), Rule::Show, t, 0);
        let (other, _) = c.notify(tagged("B"), Rule::Show, t, 0);
        assert_eq!(a, b);
        assert_ne!(a, other);
        assert_eq!(c.popups.len(), 2);
    }

    #[test]
    fn rules_and_transient_decide_the_history() {
        let (mut c, t) = (Core::default(), Instant::now());
        assert!(c.notify(inc("A", "x"), Rule::Block, t, 0).1.is_none());
        assert!(c.notify(inc("A", "x"), Rule::Silent, t, 0).1.is_some());
        assert!(c.popups.is_empty());
        assert!(c.notify(Incoming { transient: true, ..inc("A", "x") }, Rule::Show, t, 0).1.is_none());
        assert_eq!(c.popups.len(), 1);
    }

    #[test]
    fn do_not_disturb_holds_all_but_critical() {
        let (mut c, t) = (Core::default(), Instant::now());
        c.notify(inc("A", "before"), Rule::Show, t, 0);
        c.set_paused(true, t);
        for i in 0..7 {
            c.notify(inc("A", &format!("n{i}")), Rule::Show, t, 0);
        }
        c.notify(Incoming { osd: true, ..inc("A", "volume") }, Rule::Show, t, 0);
        c.notify(Incoming { urgency: Some(Urgency::Critical), ..inc("A", "fire") }, Rule::Show, t, 0);
        assert_eq!(c.popups.len(), 1);
        assert_eq!(c.waiting.len(), 8);
        // Waiting popups do not lose time.
        c.tick(t + secs(100));
        assert_eq!(c.waiting.len(), 8);
        c.set_paused(false, t + secs(100));
        let names: Vec<_> = c.popups.iter().map(|p| p.note.summary.as_str()).collect();
        assert_eq!(names, vec!["n6", "n5", "n4", "n3", "n2", "fire"]);
        assert!(c.waiting.is_empty());
    }

    #[test]
    fn actions_close_unless_resident() {
        let (mut c, t) = (Core::default(), Instant::now());
        let acts = vec![("default".to_string(), "Open".to_string()), ("reply".into(), "Reply".into())];
        let (id, _) = c.notify(Incoming { actions: acts.clone(), ..inc("A", "x") }, Rule::Show, t, 0);
        assert_eq!(c.popups[0].default_action(), Some("default"));
        assert_eq!(c.popups[0].buttons().count(), 1);
        c.invoke(id, "reply", t);
        assert_eq!(c.out, vec![Out::Action(id, "reply".into()), Out::Closed(id, Reason::Dismissed)]);
        let (id, _) = c.notify(Incoming { actions: acts, resident: true, ..inc("A", "x") }, Rule::Show, t, 0);
        c.invoke(id, "reply", t);
        assert_eq!(c.popups.len(), 1);
    }

    #[test]
    fn only_visible_popups_count_down() {
        let (mut c, t) = (Core::default(), Instant::now());
        for i in 0..7 {
            c.notify(inc("A", &format!("n{i}")), Rule::Show, t, 0);
        }
        c.tick(t + secs(9));
        let names: Vec<_> = c.popups.iter().map(|p| p.note.summary.as_str()).collect();
        assert_eq!(names, vec!["n1", "n0"]);
    }
}
