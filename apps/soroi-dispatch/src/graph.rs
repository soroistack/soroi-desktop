//! The live graph's state: every open task is a branch, each tool call is a dot on it, and a done task merges
//! into main.

use std::cmp::Reverse;
use std::collections::{BTreeSet, VecDeque};

use crate::format;
use crate::model::{AgentState, Column, Kind, Need, Task};

/// The height of a label row. Positions on the graph count in the same points.
pub const ROW: f32 = 21.0;
/// The position of a start that is long past the bottom.
const LONG_AGO: f64 = -1e7;
/// A chat with no news for this many seconds leaves the graph. It comes back when it goes on.
const QUIET: i64 = 3600;
/// Seconds a quiet lane takes to fade out.
pub const FADE: f64 = 1.2;
/// The room between two dots of a lane. One Code Mode script can make many calls at once.
const DOT_GAP: f64 = 7.0;
/// Dots that wait for their turn on a lane. More drop the oldest.
const QUEUE: usize = 40;
/// The most seconds a graph that was not drawn makes up for.
const MISSED: f64 = 60.0;
const CATCH_UP: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvKind {
    /// A task or a sub-agent started.
    Fork,
    /// Claude changed a file.
    File,
    /// Any other tool call, like a read or a command.
    Call,
    /// A message of yours.
    You,
    State(Need),
    Done,
    Closed,
    /// A sub-agent's work went back into its task.
    Back,
}

pub struct Ev {
    pub id: u64,
    pub time: f64,
    pub pos: f64,
    pub lane: u64,
    pub task: u64,
    pub kind: EvKind,
    pub text: String,
    pub failed: bool,
    pub label: bool,
    /// How far newer labels pushed this one down.
    pub dy: f32,
    /// When the label lost its place.
    pub gone: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndKind {
    Merged,
    Closed,
    /// No news for a while. The lane fades out and keeps no trace.
    Quiet,
}

pub struct End {
    pub kind: EndKind,
    pub pos: f64,
    pub time: f64,
    pub to: usize,
}

pub struct Lane {
    pub key: u64,
    pub task: u64,
    /// The sub-agent's id. None: the task's own lane.
    pub agent: Option<String>,
    pub name: String,
    pub slot: usize,
    /// Where the lane is drawn. It glides to `slot` when lanes next to it go away.
    pub at: f32,
    pub from: usize,
    pub born: f64,
    pub born_time: f64,
    pub end: Option<End>,
    /// Where the lane's state changed, oldest first.
    pub marks: Vec<(f64, Column, Need)>,
    /// The last tool call on the lane, which an error that comes next belongs to.
    call: Option<u64>,
    /// What still has to land on the lane, oldest first. True: the call failed.
    queue: VecDeque<(EvKind, String, bool)>,
    /// Where the lane's newest dot landed.
    landed: f64,
    seen: usize,
}

impl Lane {
    pub fn state(&self) -> (Column, Need) {
        self.marks.last().map_or((Column::Working, Need::None), |m| (m.1, m.2))
    }
}

#[derive(Default)]
pub struct Graph {
    pub now: f64,
    pub pos: f64,
    pub lanes: Vec<Lane>,
    pub evs: Vec<Ev>,
    /// Lights that run down main after a merge: position and time.
    pub pulses: Vec<(f64, f64)>,
    /// How many label rows fit. The view sets it.
    pub rows: usize,
    pub lane_w: f32,
    /// Your dot: where it was, the lane it goes to (0: main) and since when.
    pub head: (f32, u64, f64),
    /// The frame that drew it last.
    pub shown: u64,
    ids: u64,
    speed: f64,
    last: f64,
    started: bool,
}

enum News {
    Tool(EvKind, String),
    Failed,
    You(String),
}

/// What a card's log says since `n` pushes ago, oldest first.
fn news(t: &Task, n: usize) -> Vec<News> {
    let mut v: Vec<News> = t
        .log
        .iter()
        .rev()
        .flat_map(|e| {
            let lines: Vec<&str> = if e.kind == Kind::Script { e.text.lines().rev().collect() } else { vec![&e.text] };
            lines.into_iter().map(move |l| (e.kind, l)).collect::<Vec<_>>()
        })
        .take(n)
        .filter_map(|(k, s)| match k {
            Kind::Tool | Kind::Script => Some(tool_call(s)).map(|(k, s)| News::Tool(k, s)),
            Kind::Error => Some(News::Failed),
            Kind::You => s.lines().find(|l| !l.trim().is_empty()).map(|l| News::You(format::line(l.trim(), 160))),
            Kind::Claude | Kind::Note | Kind::Outcome => None,
        })
        .collect();
    v.reverse();
    v
}

/// A tool line in a few words. A changed file shows with its folder: `views/board.rs`.
fn tool_call(line: &str) -> (EvKind, String) {
    let (tool, rest) = line.split_once("  ").unwrap_or((line, ""));
    let rest = rest.trim();
    let tail = |n: usize| {
        let mut parts: Vec<&str> = rest.rsplit('/').take(n).collect();
        parts.reverse();
        parts.join("/")
    };
    let text = match tool {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => return (EvKind::File, tail(2)),
        "Read" => format!("read {}", tail(1)),
        "Bash" => {
            let mut c = rest;
            while (c.starts_with("cd ") || c.starts_with("export "))
                && let Some(i) = c.find("&& ").map(|i| i + 3).or_else(|| c.find("; ").map(|i| i + 2))
            {
                c = c[i..].trim_start();
            }
            c.to_string()
        }
        _ => format!("{} {rest}", tool.rsplit("__").next().unwrap_or(tool).replace('_', " ")),
    };
    (EvKind::Call, format::line(text.trim(), 160))
}

fn quiet(t: &Task) -> bool {
    format::now() - t.updated.max(t.entered) > QUIET && t.running_agents() == 0
}

/// What the labels call a task: its ticket, or the start of its title.
fn name(t: &Task) -> String {
    if t.ticket.is_empty() { t.title.clone() } else { t.ticket.clone() }
}

impl Graph {
    /// Takes in what changed on the board since the last frame. A hidden window draws no frames, so this
    /// moves the graph through the time it missed. What happened in that time lands in the last seconds.
    pub fn tick(&mut self, now: f64, tasks: &[&Task]) {
        if !self.started {
            self.now = now;
            self.seed(tasks);
            return;
        }
        self.now = self.now.max(now - MISSED);
        loop {
            let dt = (now - self.now).clamp(0.0, 0.1);
            self.now += dt;
            let left = now - self.now;
            self.step(dt, tasks, left < CATCH_UP);
            if left < 1e-6 {
                break;
            }
        }
    }

    fn step(&mut self, dt: f64, tasks: &[&Task], news: bool) {
        let now = self.now;
        let working = tasks.iter().filter(|t| t.column == Column::Working).count();
        if self.moving(working) {
            // Calls that wait for their turn speed it up, so the graph never falls far behind.
            let wait = self.lanes.iter().map(|l| l.queue.len()).max().unwrap_or(0);
            let want = ((12.0 + 2.5 * working as f64).min(30.0) + 3.0 * wait as f64).min(90.0);
            self.speed += (want - self.speed) * (1.0 - (-dt * 4.0).exp());
            self.pos += dt * self.speed;
        } else {
            self.speed = 0.0;
        }
        if news {
            self.end_lanes(tasks);
            for t in tasks.iter().filter(|t| t.column != Column::Done && !quiet(t)) {
                self.follow(t);
            }
        }
        self.place_labels(1.0 - (-dt as f32 * 10.0).exp());
        for l in &mut self.lanes {
            l.at += (l.slot as f32 - l.at) * (1.0 - (-dt as f32 * 6.0).exp());
        }
        let bottom = self.pos - (self.rows as f64 + 4.0) * ROW as f64;
        let lanes = self.lanes.len();
        self.lanes.retain(|l| {
            l.end.as_ref().is_none_or(|e| match e.kind {
                EndKind::Quiet => now - e.time < FADE,
                _ => e.pos > bottom - 60.0,
            })
        });
        let lanes_left = &self.lanes;
        self.evs.retain(|e| e.pos > bottom && lanes_left.iter().any(|l| l.key == e.lane));
        if self.lanes.len() < lanes {
            self.pack();
        }
        self.pulses.retain(|p| now - p.1 < 1.6);
    }

    /// The graph scrolls while Claude works, and a moment longer so the last change gets its room.
    pub fn moving(&self, working: usize) -> bool {
        working > 0 || self.now - self.last < 2.5 || self.lanes.iter().any(|l| !l.queue.is_empty())
    }

    /// Lanes still fade out or glide to their place.
    pub fn settling(&self) -> bool {
        let fades = |l: &Lane| l.end.as_ref().is_some_and(|e| e.kind == EndKind::Quiet);
        self.lanes.iter().any(|l| fades(l) || (l.at - l.slot as f32).abs() > 0.02)
    }

    /// Closes the gaps that lanes leave behind.
    fn pack(&mut self) {
        let used: BTreeSet<usize> = self.lanes.iter().map(|l| l.slot).collect();
        let new = |s: usize| used.iter().position(|u| *u == s).map_or(0, |i| i + 1);
        for l in &mut self.lanes {
            l.slot = new(l.slot);
            l.from = new(l.from);
            if let Some(e) = &mut l.end {
                e.to = new(e.to);
            }
        }
    }

    /// The task's own open lane.
    pub fn lane(&self, task: u64) -> Option<&Lane> {
        self.lanes.iter().find(|l| l.task == task && l.agent.is_none() && l.end.is_none())
    }

    pub fn slots(&self) -> usize {
        self.lanes.iter().map(|l| l.slot).max().unwrap_or(0)
    }

    fn id(&mut self) -> u64 {
        self.ids += 1;
        self.ids
    }

    fn free_slot(&self) -> usize {
        let used =
            |s: usize| self.lanes.iter().any(|l| l.slot == s && l.end.as_ref().is_none_or(|e| self.pos - e.pos < 90.0));
        (1..).find(|s| !used(*s)).unwrap_or(1)
    }

    fn new_lane(&mut self, t: &Task, agent: Option<String>, name: String, slot: usize, from: usize) -> usize {
        let key = self.id();
        self.lanes.push(Lane {
            key,
            task: t.id,
            agent,
            name,
            slot,
            at: slot as f32,
            from,
            born: self.pos,
            born_time: self.now,
            end: None,
            marks: vec![(LONG_AGO, Column::Working, Need::None)],
            call: None,
            queue: VecDeque::new(),
            landed: LONG_AGO,
            seen: 0,
        });
        self.lanes.len() - 1
    }

    fn event(&mut self, lane: usize, kind: EvKind, text: &str) {
        // Files show only where the text has room. The rest push older labels down.
        let room = self.evs.iter().rev().find(|e| e.label && e.gone.is_none());
        let room = room.map_or(f32::INFINITY, |e| (self.pos - e.pos) as f32 + e.dy);
        let label = match kind {
            EvKind::Call => room >= ROW * 1.4,
            EvKind::File if room < ROW => {
                // A changed file takes the place of a call that just came in.
                let last = self.evs.iter_mut().rev().find(|e| e.label && e.gone.is_none());
                let last = last.filter(|e| e.kind == EvKind::Call);
                last.map(|e| e.gone = Some(self.now)).is_some()
            }
            EvKind::Back => room >= ROW,
            _ => true,
        };
        let id = self.id();
        let l = &mut self.lanes[lane];
        l.landed = self.pos;
        if matches!(kind, EvKind::File | EvKind::Call) {
            l.call = Some(id);
        }
        self.evs.push(Ev {
            id,
            time: self.now,
            pos: self.pos,
            lane: l.key,
            task: l.task,
            kind,
            text: text.to_string(),
            failed: false,
            label,
            dy: 0.0,
            gone: None,
        });
        self.last = self.now;
    }

    /// Ends the lanes of tasks that are done or went quiet, and of sub-agents that finished.
    fn end_lanes(&mut self, tasks: &[&Task]) {
        for i in 0..self.lanes.len() {
            let l = &self.lanes[i];
            if l.end.is_some() {
                continue;
            }
            let task = tasks.iter().find(|t| t.id == l.task);
            let open = task.filter(|t| t.column != Column::Done && !quiet(t));
            // A sub-agent's last calls land before it goes back.
            if l.agent.is_some() && open.is_some() && !l.queue.is_empty() {
                continue;
            }
            if l.agent.is_none() && open.is_none() && task.is_some_and(|t| t.column != Column::Done) {
                self.lanes[i].end = Some(End { kind: EndKind::Quiet, pos: self.pos, time: self.now, to: 0 });
                continue;
            }
            let (kind, end, to) = match (&l.agent, open, task) {
                (Some(a), Some(t), _) => {
                    let state = t.agents.iter().find(|x| x.id == *a).map(|x| x.state);
                    match (state, self.lane(t.id)) {
                        (Some(AgentState::Running), Some(_)) => continue,
                        (Some(AgentState::Done), Some(p)) => (EvKind::Back, EndKind::Merged, p.slot),
                        _ => (EvKind::Closed, EndKind::Closed, 0),
                    }
                }
                (None, Some(_), _) => continue,
                (None, None, Some(_)) => (EvKind::Done, EndKind::Merged, 0),
                _ => (EvKind::Closed, EndKind::Closed, 0),
            };
            let text = match (&l.agent, task) {
                (None, Some(t)) => t.title.clone(),
                _ => l.name.clone(),
            };
            self.event(i, kind, &text);
            self.lanes[i].queue.clear();
            self.lanes[i].end = Some(End { kind: end, pos: self.pos, time: self.now, to });
            if kind == EvKind::Done {
                self.pulses.push((self.pos, self.now));
            }
        }
    }

    /// Adds what an open task did since the last frame.
    fn follow(&mut self, t: &Task) {
        let find = |g: &Graph| g.lanes.iter().position(|l| l.task == t.id && l.agent.is_none() && l.end.is_none());
        let i = find(self).unwrap_or_else(|| {
            let i = self.new_lane(t, None, name(t), self.free_slot(), 0);
            self.lanes[i].seen = t.pushed;
            self.event(i, EvKind::Fork, &t.title);
            i
        });
        self.lanes[i].name = name(t);
        let new = t.pushed.saturating_sub(self.lanes[i].seen).min(QUEUE);
        self.lanes[i].seen = t.pushed;
        for n in if new > 0 { news(t, new) } else { Vec::new() } {
            match n {
                News::Tool(kind, s) => self.lanes[i].queue.push_back((kind, s, false)),
                News::You(s) => self.lanes[i].queue.push_back((EvKind::You, s, false)),
                News::Failed => self.fail(i),
            }
        }
        self.land(i);
        if self.lanes[i].queue.is_empty() && self.lanes[i].state() != (t.column, t.need) {
            self.lanes[i].marks.push((self.pos, t.column, t.need));
            if t.column == Column::NeedsYou {
                self.event(i, EvKind::State(t.need), &t.title);
            }
        }
        for a in &t.agents {
            let sub = |l: &Lane| l.task == t.id && l.agent.as_ref() == Some(&a.id) && l.end.is_none();
            if let Some(s) = self.lanes.iter().position(sub) {
                let new = a.steps.iter().skip(self.lanes[s].seen).map(|l| tool_call(l)).map(|(k, s)| (k, s, false));
                self.lanes[s].queue.extend(new);
                self.lanes[s].seen = a.steps.len();
                self.land(s);
            } else if a.state == AgentState::Running {
                let s =
                    self.new_lane(t, Some(a.id.clone()), a.description.clone(), self.free_slot(), self.lanes[i].slot);
                self.lanes[s].seen = a.steps.len();
                self.event(s, EvKind::Fork, &a.description);
            }
        }
    }

    /// Puts the next dots of a lane on the graph, each with some room to the one before it.
    fn land(&mut self, lane: usize) {
        let l = &mut self.lanes[lane];
        let drop = l.queue.len().saturating_sub(QUEUE);
        l.queue.drain(..drop);
        while let Some(next) = self.lanes[lane].queue.front() {
            if next.0 != EvKind::You && self.pos - self.lanes[lane].landed < DOT_GAP {
                break;
            }
            let Some((kind, text, failed)) = self.lanes[lane].queue.pop_front() else { break };
            self.event(lane, kind, &text);
            if let Some(e) = self.evs.last_mut() {
                e.failed = failed;
            }
        }
    }

    /// Marks the lane's last tool call as failed.
    fn fail(&mut self, lane: usize) {
        let l = &mut self.lanes[lane];
        if let Some(c) = l.queue.iter_mut().rev().find(|c| c.0 != EvKind::You) {
            c.2 = true;
        } else if let Some(e) = self.evs.iter_mut().rev().find(|e| Some(e.id) == l.call) {
            e.failed = true;
        }
    }

    fn place_labels(&mut self, k: f32) {
        let mut prev = f32::NEG_INFINITY;
        for e in self.evs.iter_mut().rev().filter(|e| e.label && e.gone.is_none()) {
            let want = (self.pos - e.pos) as f32;
            e.dy += ((prev + ROW - want).max(0.0) - e.dy) * k;
            let limit = if matches!(e.kind, EvKind::File | EvKind::Call | EvKind::Back) { 3.0 } else { 8.0 };
            if e.dy > limit * ROW {
                e.gone = Some(self.now);
                continue;
            }
            prev = want + e.dy;
        }
    }

    /// Fills the graph from the cards, so it never starts empty. The log has no times, so file
    /// changes spread between a card's start and its last change. The other calls fill the room between them.
    fn seed(&mut self, tasks: &[&Task]) {
        *self = Graph {
            now: self.now,
            rows: self.rows,
            lane_w: self.lane_w,
            head: self.head,
            shown: self.shown,
            ids: self.ids,
            ..Default::default()
        };
        self.started = true;
        self.last = f64::NEG_INFINITY;
        let of = |c: Column| {
            let mut v: Vec<&Task> =
                tasks.iter().copied().filter(|t| t.column == c && (c == Column::Done || !quiet(t))).collect();
            v.sort_by_key(|t| (t.entered, t.id));
            v
        };
        let (waiting, working, mut done) = (of(Column::NeedsYou), of(Column::Working), of(Column::Done));
        done.sort_by_key(|t| Reverse(t.entered));
        done.truncate(3);
        let open = waiting.len() + working.len();
        let left = self.rows.saturating_sub(open + done.len());
        let per_working = (left / working.len().max(1)).clamp(1, 8);
        let left = left.saturating_sub(per_working * working.len() + open);
        let per_waiting = (left / waiting.len().max(1)).min(3);
        let mut items: Vec<(i64, usize, EvKind, String, bool)> = Vec::new();
        // Per lane: the calls after its newest label, then after the one before it, and so on.
        let mut between: Vec<Vec<Vec<(EvKind, bool)>>> = Vec::new();
        for (n, t) in waiting.iter().chain(&working).chain(&done).enumerate() {
            let slot = if t.column == Column::Done { self.slots() + 1 } else { n + 1 };
            let i = self.new_lane(t, None, name(t), slot, 0);
            let l = &mut self.lanes[i];
            (l.born, l.born_time, l.seen) = (LONG_AGO, self.now - 60.0, t.pushed);
            if t.column != Column::Done {
                items.push((t.created, i, EvKind::Fork, t.title.clone(), false));
            }
            let (end, per) = match t.column {
                Column::Working => (t.updated, per_working),
                Column::NeedsYou => (t.entered, per_waiting),
                Column::Done => (t.entered, 0),
            };
            match t.column {
                Column::Working => {}
                Column::NeedsYou => items.push((end, i, EvKind::State(t.need), t.title.clone(), false)),
                Column::Done => items.push((end, i, EvKind::Done, t.title.clone(), false)),
            }
            let gap = ((end - t.created) / (per as i64 + 2)).clamp(0, 40);
            let mut failed = false;
            let mut back = 0;
            let mut calls = vec![Vec::new()];
            for n in news(t, usize::MAX).into_iter().rev() {
                let (kind, s) = match n {
                    News::Failed => {
                        failed = true;
                        continue;
                    }
                    News::Tool(kind, s) => (kind, s),
                    News::You(s) => (EvKind::You, s),
                };
                let failed = std::mem::take(&mut failed) && kind != EvKind::You;
                if kind == EvKind::Call || (back == per && kind == EvKind::File) {
                    if let Some(v) = calls.last_mut() {
                        v.push((kind, failed));
                    }
                } else if back < per {
                    back += 1;
                    items.push((end - gap * back as i64, i, kind, s, failed));
                    calls.push(Vec::new());
                }
            }
            between.push(calls);
        }
        items.sort_by_key(|x| x.0);
        let skip = items.len().saturating_sub(self.rows);
        let kept = items.len() - skip;
        for i in 0..self.lanes.len() {
            let t = tasks.iter().find(|t| t.id == self.lanes[i].task);
            if let Some(t) = t.filter(|t| t.column == Column::NeedsYou) {
                self.lanes[i].marks[0] = (LONG_AGO, t.column, t.need);
            }
        }
        for (n, (_, i, kind, text, failed)) in items.into_iter().skip(skip).enumerate() {
            let back = kept - n;
            let pos = -(back as f64 * ROW as f64 + (back * 5 % 7) as f64);
            self.event(i, kind, &text);
            let Some(e) = self.evs.last_mut() else { continue };
            (e.pos, e.time, e.failed, e.label) = (pos, self.now - 60.0, failed, true);
            let l = &mut self.lanes[i];
            match kind {
                EvKind::Fork => l.born = pos,
                EvKind::State(need) => {
                    l.marks = vec![(LONG_AGO, Column::Working, Need::None), (pos, Column::NeedsYou, need)];
                }
                EvKind::Done => l.end = Some(End { kind: EndKind::Merged, pos, time: self.now - 60.0, to: 0 }),
                _ => {}
            }
        }
        let bottom = -((self.rows + 2) as f64 * ROW as f64);
        for (i, calls) in between.into_iter().enumerate() {
            let key = self.lanes[i].key;
            let mut at: Vec<f64> =
                self.evs.iter().rev().filter(|e| e.lane == key && e.kind != EvKind::Fork).map(|e| e.pos).collect();
            if self.lanes[i].state().0 == Column::Working && self.lanes[i].end.is_none() {
                at.insert(0, 0.0);
            }
            at.push(self.lanes[i].born.max(bottom));
            for (room, calls) in at.windows(2).zip(calls) {
                let mut pos = room[0];
                for (n, (kind, failed)) in calls.into_iter().enumerate() {
                    // Uneven steps, like calls that came in over time.
                    pos -= DOT_GAP + ((n * 5 + i * 3) % 7) as f64;
                    if pos < room[1] + DOT_GAP {
                        break;
                    }
                    self.event(i, kind, "");
                    let Some(e) = self.evs.last_mut() else { break };
                    (e.pos, e.time, e.failed, e.label) = (pos, self.now - 60.0, failed, false);
                }
            }
            self.lanes[i].call = None;
        }
        // A done card older than what fits has no lane to show.
        let shown: Vec<u64> = done.iter().map(|t| t.id).collect();
        self.lanes.retain(|l| l.end.is_some() || !shown.contains(&l.task));
        self.last = f64::NEG_INFINITY;
        self.place_labels(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u64, column: Column, need: Need) -> Task {
        let mut t = Task::new(id, &format!("Task {id}"), "/tmp".into(), "go");
        t.set(column, need, "");
        t
    }

    /// Lets the graph run, so everything that waits lands.
    fn run(g: &mut Graph, tasks: &[&Task]) {
        for _ in 0..60 {
            g.tick(g.now + 0.1, tasks);
        }
    }

    fn kinds(g: &Graph, task: u64) -> Vec<EvKind> {
        g.evs.iter().filter(|e| e.task == task).map(|e| e.kind).collect()
    }

    #[test]
    fn a_task_goes_from_fork_to_merge() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let mut other = task(1, Column::NeedsYou, Need::Question);
        g.tick(1.0, &[&other]);
        assert!(g.lane(1).is_some_and(|l| l.state().0 == Column::NeedsYou));

        let mut t = task(2, Column::Working, Need::None);
        g.tick(1.1, &[&other, &t]);
        t.push_script("Bash  cd /tmp && cargo test");
        t.push_script("Edit  src/views/board.rs");
        t.push(Kind::Error, "String to replace not found");
        t.push_script("Edit  src/app.rs");
        t.push_script("Bash  cargo test");
        t.push(Kind::Error, "Exit code 1");
        run(&mut g, &[&other, &t]);
        let calls: Vec<&Ev> = g.evs.iter().filter(|e| matches!(e.kind, EvKind::File | EvKind::Call)).collect();
        assert!(calls.windows(2).all(|w| w[1].pos - w[0].pos >= DOT_GAP));
        let calls: Vec<(&str, bool)> = calls.iter().map(|e| (e.text.as_str(), e.failed)).collect();
        assert_eq!(
            calls,
            [("cargo test", false), ("views/board.rs", true), ("src/app.rs", false), ("cargo test", true)]
        );

        t.set(Column::NeedsYou, Need::Review, "ready");
        run(&mut g, &[&other, &t]);
        assert!(g.lane(2).is_some_and(|l| l.state().0 == Column::NeedsYou));
        t.set(Column::Done, Need::None, "ready");
        g.tick(g.now + 0.1, &[&other, &t]);
        assert!(g.lane(2).is_none());
        assert_eq!(kinds(&g, 2).first(), Some(&EvKind::Fork));
        assert!(kinds(&g, 2).ends_with(&[EvKind::State(Need::Review), EvKind::Done]));

        other.archived = true;
        g.tick(g.now + 0.1, &[&t]);
        assert_eq!(kinds(&g, 1).last(), Some(&EvKind::Closed));
    }

    #[test]
    fn the_graph_goes_on_while_it_is_not_drawn() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let mut t = task(1, Column::Working, Need::None);
        g.tick(1.0, &[&t]);
        t.push_script("Edit  src/app.rs");
        run(&mut g, &[&t]);
        let (at, first) = (g.pos, g.evs.last().map(|e| e.id));
        t.push_script("Read  src/a.rs");
        t.push_script("Read  src/b.rs");
        g.tick(g.now + 20.0, &[&t]);
        assert!(g.pos - at > 200.0);
        assert!(g.evs.iter().any(|e| Some(e.id) == first));
        assert_eq!(kinds(&g, 1), [EvKind::Fork, EvKind::File, EvKind::Call, EvKind::Call]);
    }

    #[test]
    fn a_quiet_chat_leaves_and_comes_back() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let (mut a, b) = (task(1, Column::NeedsYou, Need::Question), task(2, Column::NeedsYou, Need::Question));
        g.tick(1.0, &[&a, &b]);
        a.updated -= QUIET + 1;
        a.entered -= QUIET + 1;
        g.tick(1.1, &[&a, &b]);
        assert!(g.lane(1).is_none());
        g.tick(1.2 + FADE, &[&a, &b]);
        assert_eq!(kinds(&g, 1), []);
        assert_eq!(g.lane(2).map(|l| l.slot), Some(1));

        a.set(Column::Working, Need::None, "");
        g.tick(1.3 + FADE, &[&a, &b]);
        assert_eq!(g.lane(1).map(|l| l.slot), Some(2));
    }

    #[test]
    fn a_sub_agent_is_a_branch_of_its_task() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let mut t = task(1, Column::Working, Need::None);
        g.tick(1.0, &[&t]);
        t.agents.push(crate::model::Agent { id: "a".into(), description: "Find it".into(), ..Default::default() });
        t.agents[0].state = AgentState::Running;
        g.tick(1.1, &[&t]);
        let parent = g.lane(1).map(|l| l.slot).unwrap_or_default();
        assert!(g.lanes.iter().any(|l| l.agent.is_some() && l.from == parent && l.slot != parent));
        t.agents[0].state = AgentState::Done;
        g.tick(1.2, &[&t]);
        assert_eq!(kinds(&g, 1), [EvKind::Fork, EvKind::Fork, EvKind::Back]);
        assert!(g.lane(1).is_some());
    }

    #[test]
    fn every_open_task_has_its_own_lane_in_a_full_board() {
        let tasks: Vec<Task> = (1..=33)
            .map(|i| {
                if i % 3 == 0 { task(i, Column::Working, Need::None) } else { task(i, Column::NeedsYou, Need::Review) }
            })
            .collect();
        let mut g = Graph { rows: 10, ..Default::default() };
        g.tick(1.0, &tasks.iter().collect::<Vec<_>>());
        let mut slots: Vec<usize> = tasks.iter().filter_map(|t| g.lane(t.id)).map(|l| l.slot).collect();
        slots.sort();
        slots.dedup();
        assert_eq!(slots.len(), 33);
    }
}
