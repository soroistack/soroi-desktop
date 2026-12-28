//! A list of messages that lays out and draws only the rows on screen. The other rows have a guessed
//! height. The view holds on to a row it shows, so a better height, an older page or a new width never
//! moves what the person reads.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use eframe::egui::{Align2, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::client::Client;
use crate::model::Message;
use crate::theme::{Theme, W, parts};
use crate::views::Action;
use crate::views::message::{self, Item};

/// Messages of one person closer than this go under one name.
const TOGETHER: i64 = 5 * 60_000;
const DAY: f32 = 34.0;
const NEW: f32 = 22.0;
const END: f32 = 8.0;
/// Rows this close to the view are drawn too. The buttons of a message reach over the row above.
const MARGIN: f32 = 40.0;

/// The messages to show.
pub struct List<'a> {
    /// The channel, or the first message of the thread.
    pub id: &'a str,
    pub len: usize,
    pub get: &'a dyn Fn(usize) -> &'a Message,
    /// Messages after this seq are below the "New" line.
    pub line: Option<i64>,
    pub in_thread: bool,
    /// Older messages exist on the server.
    pub older: bool,
    pub loading: bool,
}

struct Row {
    id: String,
    /// Changes with everything that changes the height.
    stamp: u64,
    height: f32,
    /// The height is measured, not guessed.
    known: bool,
    top: f32,
    label: Option<String>,
    new: bool,
    compact: bool,
}

impl Row {
    fn head(&self) -> f32 {
        self.label.as_ref().map_or(0.0, |_| DAY) + if self.new { NEW } else { 0.0 }
    }

    fn end(&self) -> f32 {
        self.top + self.head() + self.height
    }
}

/// What the rows were worked out for.
#[derive(PartialEq)]
struct Basis {
    id: String,
    rev: u64,
    width: f32,
    line: Option<i64>,
    today: NaiveDate,
}

/// What the view keeps still.
#[derive(Clone, Copy)]
enum Hold {
    Bottom,
    /// A row and the distance of its end from the top of the view. A day or a name above the text can
    /// go when an older page comes in, and the text must stay.
    Row(usize, f32),
}

/// The rows of the list from the last frame.
pub struct Rows {
    key: Option<Basis>,
    rows: Vec<Row>,
    total: f32,
    offset: f32,
    /// The largest offset that the scroll area knows.
    limit: f32,
    pub at_bottom: bool,
    cursor: Option<String>,
    /// The first row on screen.
    pub first: usize,
}

impl Default for Rows {
    fn default() -> Rows {
        Rows {
            key: None,
            rows: Vec::new(),
            total: 0.0,
            offset: 0.0,
            limit: 0.0,
            at_bottom: true,
            cursor: None,
            first: 0,
        }
    }
}

fn day(at: i64) -> Option<NaiveDate> {
    Local.timestamp_millis_opt(at).single().map(|d| d.date_naive())
}

fn day_label(d: NaiveDate, today: NaiveDate) -> String {
    match (today - d).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if d.year() == today.year() => d.format("%A, %-d %B").to_string(),
        _ => d.format("%-d %B %Y").to_string(),
    }
}

fn separator(ui: &Ui, t: &Theme, r: Rect, label: &str, new: bool) {
    let color = if new { t.readable(t.love, t.base) } else { t.muted };
    let line = if new {
        t.love.gamma_multiply(0.6)
    } else {
        t.hl_low.lerp_to_gamma(t.hl_med, 0.6)
    };
    let w = parts::text_size(ui.painter(), label, W::Medium, 11.5).x;
    let (left, right) = (r.min.x + 20.0, r.max.x - 20.0);
    let text = if new { right - w / 2.0 } else { r.center().x };
    ui.painter()
        .hline(left..=text - w / 2.0 - 12.0, r.center().y, Stroke::new(1.0, line));
    if !new {
        ui.painter()
            .hline(text + w / 2.0 + 12.0..=right, r.center().y, Stroke::new(1.0, line));
    }
    parts::text(
        ui.painter(),
        pos2(text, r.center().y),
        Align2::CENTER_CENTER,
        label,
        W::Medium,
        11.5,
        color,
    );
}

fn stamp(m: &Message, compact: bool, c: &Client) -> u64 {
    let mut h = DefaultHasher::new();
    let failed = m
        .files
        .iter()
        .filter(|f| c.pictures.failed(&crate::backend::file_path(&f.id)))
        .count();
    (&m.body, m.edited, m.deleted, m.replies > 0, m.files.len(), compact, failed).hash(&mut h);
    (m.reactions.len(), c.members.len(), c.emojis.len()).hash(&mut h);
    m.reactions.iter().for_each(|r| r.users.len().hash(&mut h));
    h.finish()
}

/// True when `m` goes under the name of the message before it.
fn together(before: &Message, m: &Message) -> bool {
    before.author == m.author && before.bot == m.bot && before.via == m.via && !before.deleted && !m.deleted && m.at - before.at < TOGETHER
}

/// The height of something, without drawing it.
fn measure(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) -> f32 {
    let at = pos2(ui.max_rect().min.x, -10_000.0);
    let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(width, 0.0))).invisible());
    u.spacing_mut().item_spacing = vec2(0.0, 0.0);
    add(&mut u);
    u.cursor().min.y - at.y
}

impl Rows {
    /// Works out the rows again when the messages, the width or the day changed. Known heights stay.
    fn plan(&mut self, c: &Client, l: &List, width: f32) {
        let key = Basis {
            id: l.id.to_string(),
            rev: c.rev,
            width,
            line: l.line,
            today: Local::now().date_naive(),
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let same_width = self.key.as_ref().is_some_and(|k| k.width == width);
        let old: HashMap<String, (u64, f32)> = std::mem::take(&mut self.rows)
            .into_iter()
            .filter(|r| r.known && same_width)
            .map(|r| (r.id, (r.stamp, r.height)))
            .collect();
        let mut last: Option<(&Message, Option<NaiveDate>)> = None;
        let mut lined = false;
        for i in 0..l.len {
            let m = (l.get)(i);
            let d = day(m.at);
            let label = if l.in_thread {
                (i == 1).then(|| match l.len - 1 {
                    1 => "1 reply".into(),
                    n => format!("{n} replies"),
                })
            } else {
                d.filter(|_| last.is_none_or(|(_, before)| before != d))
                    .map(|d| day_label(d, key.today))
            };
            let first_new = !lined && l.line.is_some_and(|line| m.seq > line) && m.author != c.me;
            lined |= first_new;
            // Without a read message above, the line would say nothing.
            let new = first_new && last.is_some();
            let compact = label.is_none() && !new && last.is_some_and(|(before, _)| together(before, m));
            let stamp = stamp(m, compact, c);
            let known = old.get(&m.id).filter(|(s, _)| *s == stamp).map(|(_, h)| *h);
            self.rows.push(Row {
                id: m.id.clone(),
                stamp,
                height: known.unwrap_or_else(|| message::guess(m, compact, l.in_thread, width)),
                known: known.is_some(),
                top: 0.0,
                label,
                new,
                compact,
            });
            last = Some((m, d));
        }
        self.key = Some(key);
    }

    /// Puts the rows under each other. A short channel sits at the bottom, next to the composer.
    fn stack(&mut self, l: &List, view: f32, tail: f32) {
        let rows: f32 = self.rows.iter().map(|r| r.head() + r.height).sum();
        let mut y = match l.in_thread {
            true => END,
            false => (view - rows - tail).max(if l.older { 30.0 } else { 12.0 }),
        };
        for r in &mut self.rows {
            r.top = y;
            y = r.end();
        }
        self.total = y + tail;
    }

    fn at(&self, y: f32) -> usize {
        self.rows.partition_point(|r| r.end() <= y)
    }

    /// The rows between two places in the list.
    fn between(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let first = self.at(from);
        first..self.rows.partition_point(|r| r.top < to).max(first)
    }

    /// The row that stays where it is: the first one on screen with a sure height.
    fn anchor(&self, view: f32) -> Option<(String, f32)> {
        let mut seen = self.between(self.offset, self.offset + view);
        let i = seen.clone().find(|i| self.rows[*i].known).or(seen.next())?;
        Some((self.rows[i].id.clone(), self.rows[i].end() - self.offset))
    }

    fn scroll(&self, hold: Hold, view: f32) -> f32 {
        let y = match hold {
            Hold::Bottom => self.total - view,
            Hold::Row(i, at) => self.rows[i].end() - at,
        };
        y.min(self.total - view).max(0.0)
    }
}

pub fn show(ui: &mut Ui, t: &Theme, c: &Client, s: &mut Rows, l: &List, actions: &mut Vec<Action>) {
    if s.key.as_ref().is_some_and(|k| k.id != l.id) {
        *s = Rows::default();
    }
    let view = ui.available_height();
    let width = ui.available_width() - ui.spacing().scroll.allocated_width();

    // Page Up and Page Down scroll the thread when it is open, else the channel.
    if l.in_thread || c.thread.is_none() {
        let hit = |k| f32::from(u8::from(ui.input_mut(|i| i.consume_key(Modifiers::NONE, k))));
        let pages = hit(Key::PageDown) - hit(Key::PageUp);
        if pages != 0.0 {
            s.offset = (s.offset + pages * view * 0.85).clamp(0.0, (s.total - view).max(0.0));
            s.at_bottom = s.offset >= s.total - view - 1.0;
        }
    }
    let held = if s.at_bottom { None } else { s.anchor(view) };
    s.plan(c, l, width);

    let mut nothing = Vec::new();
    // When the person wrote last, if nobody wrote after that.
    let mut mine = l
        .len
        .checked_sub(1)
        .map(l.get)
        .filter(|m| m.author == c.me && m.bot.is_none() && !m.deleted)
        .map(|m| m.at);
    let waiting: Vec<_> = c
        .pending
        .iter()
        .filter(|p| match &p.out.parent {
            Some(root) => l.in_thread && root == l.id,
            None => !l.in_thread && p.out.room == l.id,
        })
        .map(|p| {
            let compact = mine.replace(p.at).is_some_and(|at| p.at - at < TOGETHER);
            let h = measure(ui, width, |ui| message::pending(ui, t, c, p, compact, &mut nothing));
            (p, compact, h)
        })
        .collect();
    let tail = waiting.iter().map(|(.., h)| h).sum::<f32>() + END;

    let mut size = |ui: &mut Ui, s: &mut Rows, i: usize| {
        let item = Item {
            m: (l.get)(i),
            compact: s.rows[i].compact,
            in_thread: l.in_thread,
        };
        let h = measure(ui, width, |ui| {
            message::show(ui, t, c, &item, &mut nothing);
        });
        s.rows[i].height = h;
        s.rows[i].known = true;
    };
    s.stack(l, view, tail);
    let mut hold = match held {
        None => Hold::Bottom,
        Some((id, at)) => match s.rows.iter().position(|r| r.id == id) {
            Some(i) => Hold::Row(i, at),
            // The message is gone, so the row that took its place stays.
            None => match s.at(s.offset) {
                i if i < s.rows.len() => Hold::Row(i, s.rows[i].end() - s.offset),
                _ => Hold::Bottom,
            },
        },
    };
    // The message picked with the keyboard comes into view once.
    let picked = c.cursor.as_ref().filter(|k| k.thread == l.in_thread).map(|k| &k.id);
    if picked != s.cursor.as_ref() {
        s.cursor = picked.cloned();
        if let Some(i) = picked.and_then(|id| s.rows.iter().position(|r| r.id == *id)) {
            if !s.rows[i].known {
                size(ui, s, i);
                s.stack(l, view, tail);
            }
            let (y, r) = (s.scroll(hold, view), &s.rows[i]);
            if r.top - 12.0 < y {
                hold = Hold::Row(i, 12.0 + r.end() - r.top);
            } else if r.end() + 12.0 > y + view {
                hold = Hold::Row(i, view - 12.0);
            }
        }
    }
    loop {
        s.offset = s.scroll(hold, view);
        let near = s.between(s.offset - MARGIN, s.offset + view + MARGIN);
        let guessed: Vec<usize> = near.filter(|i| !s.rows[*i].known).collect();
        if guessed.is_empty() {
            break;
        }
        guessed.into_iter().for_each(|i| size(ui, s, i));
        s.stack(l, view, tail);
    }

    let out = ScrollArea::vertical()
        .id_salt(("messages", l.in_thread, l.id))
        .auto_shrink([false, false])
        .vertical_scroll_offset(s.offset)
        .show_viewport(ui, |ui, seen| {
            let (all, _) = ui.allocate_exact_size(vec2(width, s.total), Sense::hover());
            let mut place = |y: f32| {
                let r = Rect::from_min_max(pos2(all.min.x, all.min.y + y), all.max);
                let mut u = ui.new_child(UiBuilder::new().max_rect(r));
                u.spacing_mut().item_spacing = vec2(0.0, 0.0);
                u
            };
            if l.loading && seen.min.y < 30.0 {
                parts::text(
                    place(0.0).painter(),
                    pos2(all.center().x, all.min.y + 15.0),
                    Align2::CENTER_CENTER,
                    "Loading older messages…",
                    W::Regular,
                    12.0,
                    t.muted,
                );
            }
            for i in s.between(seen.min.y - MARGIN, seen.max.y + MARGIN) {
                let r = &mut s.rows[i];
                let mut u = place(r.top);
                for (label, new) in [(r.label.as_deref(), false), (r.new.then_some("New"), true)] {
                    if let Some(label) = label {
                        let (rect, _) = u.allocate_exact_size(vec2(width, if new { NEW } else { DAY }), Sense::hover());
                        separator(&u, t, rect, label, new);
                    }
                }
                let item = Item {
                    m: (l.get)(i),
                    compact: r.compact,
                    in_thread: l.in_thread,
                };
                let h = message::show(&mut u, t, c, &item, actions);
                if (h - r.height).abs() > 0.5 {
                    r.height = h;
                    u.ctx().request_discard("a message has a new height");
                }
            }
            let mut y = s.total - tail;
            for (p, compact, h) in &waiting {
                message::pending(&mut place(y), t, c, p, *compact, actions);
                y += h;
            }
        });
    s.first = s.at(s.offset);
    // The scroll area pulls a longer list back to its old end for one frame.
    if s.offset <= s.limit {
        s.offset = out.state.clamped_offset().y;
    }
    s.limit = (s.total - view).max(0.0);
    s.at_bottom = s.offset >= s.total - view - 1.0;
    if l.older && !l.loading && s.offset < view && (!s.at_bottom || s.total <= view) {
        actions.push(Action::Older);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, RawInput};

    use super::*;
    use crate::backend::Worker;
    use crate::demo::Demo;

    struct Window {
        ctx: Context,
        c: Client,
        s: Rows,
        list: Vec<Message>,
        size: eframe::egui::Vec2,
    }

    impl Window {
        fn new(messages: usize) -> Window {
            let ctx = Context::default();
            crate::theme::install(&ctx);
            let worker = Worker::new(&ctx, |_| std::sync::Arc::new(Demo::new(|_| {})));
            let mut w = Window {
                c: Client::new(worker, None, true, false),
                ctx,
                s: Rows::default(),
                list: (0..messages as i64).map(|i| message(i + 1000)).collect(),
                size: vec2(900.0, 700.0),
            };
            w.frame();
            w
        }

        fn frame(&mut self) -> Vec<Action> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut out = self.ctx.run_ui(input, |ui| {
                let l = List {
                    id: "room",
                    len: self.list.len(),
                    get: &|i| &self.list[i],
                    line: None,
                    in_thread: false,
                    older: true,
                    loading: false,
                };
                show(ui, &Theme::MAIN, &self.c, &mut self.s, &l, &mut actions);
            });
            out.textures_delta.clear();
            actions
        }

        fn scroll(&mut self, by: f32) {
            self.s.offset += by;
            self.s.at_bottom = false;
            self.frame();
        }

        /// Where a message ends on screen.
        fn place(&self, id: &str) -> f32 {
            self.s.rows.iter().find(|r| r.id == id).unwrap().end() - self.s.offset
        }

        fn middle(&self) -> String {
            self.s.rows[self.s.at(self.s.offset + self.size.y / 2.0)].id.clone()
        }

        fn measured(&self) -> usize {
            self.s.rows.iter().filter(|r| r.known).count()
        }
    }

    /// Texts of many lengths, so the guessed heights are often wrong.
    fn message(seq: i64) -> Message {
        let words = ["Tere", "kas homme sobib", "**valmis**", "https://soroi.dev/\n- üks\n- kaks", "👍"];
        Message {
            id: seq.to_string(),
            seq,
            author: format!("p{}", seq / 3 % 4),
            body: (0..(seq * 7 % 60))
                .map(|i| words[(i + seq) as usize % 5])
                .collect::<Vec<_>>()
                .join(" "),
            at: 1_700_000_000_000 + seq * 60_000,
            ..Default::default()
        }
    }

    #[test]
    fn a_long_channel_lays_out_only_what_shows() {
        let mut w = Window::new(5000);
        assert!(w.s.at_bottom && w.measured() < 60, "{} rows", w.measured());
        w.size.x = 700.0;
        w.frame();
        assert!(w.s.at_bottom && w.measured() < 60, "{} rows after a resize", w.measured());
    }

    #[test]
    fn scrolling_moves_the_messages_by_exactly_the_wheel() {
        let mut w = Window::new(400);
        for _ in 0..150 {
            let id = w.middle();
            let before = w.place(&id);
            w.scroll(-97.0);
            assert!((w.place(&id) - before - 97.0).abs() < 0.6, "{id} jumped");
        }
    }

    #[test]
    fn what_the_person_reads_stays_in_place() {
        let mut w = Window::new(200);
        w.scroll(-w.s.offset);
        let id = w.middle();
        let before = w.place(&id);
        let still = |w: &Window, what: &str| assert!((w.place(&id) - before).abs() < 0.6, "{what} moved the text");

        w.list.splice(0..0, (900..1000).map(message));
        w.c.rev += 1;
        for _ in 0..3 {
            w.frame();
            still(&w, "an older page");
        }
        w.list.push(message(1200));
        w.c.rev += 1;
        w.frame();
        still(&w, "a new message");
        assert!(!w.s.at_bottom);
    }

    #[test]
    fn a_message_picked_with_the_keyboard_comes_into_view() {
        let mut w = Window::new(300);
        for id in ["1010", "1290", "1289"] {
            w.c.cursor = Some(crate::client::Cursor {
                thread: false,
                id: id.into(),
            });
            w.frame();
            w.frame();
            let r = w.s.rows.iter().find(|r| r.id == id).unwrap();
            assert!(r.top >= w.s.offset && r.end() <= w.s.offset + w.size.y, "{id}");
        }
    }

    #[test]
    fn at_the_bottom_new_messages_show_and_older_ones_do_not_load() {
        let mut w = Window::new(200);
        assert!(w.frame().is_empty(), "nothing loads at the newest message");
        w.list.push(message(1200));
        w.c.rev += 1;
        w.frame();
        assert!((w.place("1200") + END - w.size.y).abs() < 0.6);
        w.scroll(-w.s.offset);
        assert!(w.frame().iter().any(|a| matches!(a, Action::Older)));
    }
}
