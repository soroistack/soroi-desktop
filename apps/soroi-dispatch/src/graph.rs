//! The live graph's state: every open task is a branch, each file Claude changes is a dot on it, and a done
//! task merges into main.

use std::cmp::Reverse;
use std::collections::BTreeSet;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvKind {
    /// A task or a sub-agent started.
    Fork,
    /// Claude changed a file.
    File,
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
    /// The file change an error that comes next belongs to.
    change: Option<u64>,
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
    ids: u64,
    last: f64,
    started: bool,
}

enum News {
    File(String),
    /// A tool call that changes no file.
    Other,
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
            Kind::Tool | Kind::Script => Some(changed_file(s).map_or(News::Other, News::File)),
            Kind::Error => Some(News::Failed),
            Kind::You => s.lines().find(|l| !l.trim().is_empty()).map(|l| News::You(format::line(l.trim(), 160))),
            Kind::Claude | Kind::Note | Kind::Outcome => None,
        })
        .collect();
    v.reverse();
    v
}

/// The file a tool line changes, with its folder: `views/board.rs`.
fn changed_file(line: &str) -> Option<String> {
    let (tool, path) = line.split_once("  ")?;
    if !matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit") {
        return None;
    }
    let mut parts: Vec<&str> = path.trim().rsplit('/').take(2).collect();
    parts.reverse();
    Some(parts.join("/"))
}

fn quiet(t: &Task) -> bool {
    format::now() - t.updated.max(t.entered) > QUIET && t.running_agents() == 0
}

/// What the labels call a task: its ticket, or the start of its title.
fn name(t: &Task) -> String {
    if t.ticket.is_empty() { t.title.clone() } else { t.ticket.clone() }
}

impl Graph {
    /// Takes in what changed on the board since the last frame.
    pub fn tick(&mut self, now: f64, tasks: &[&Task]) {
        let dt = now - self.now;
        self.now = now;
        let behind = |t: &&&Task| self.lane(t.id).is_some_and(|l| l.seen != t.pushed);
        if !self.started || (dt > 3.0 && tasks.iter().any(|t| behind(&t))) {
            self.seed(tasks);
            return;
        }
        let dt = dt.min(0.1);
        let working = tasks.iter().filter(|t| t.column == Column::Working).count();
        if self.moving(working) {
            self.pos += dt * (12.0 + 2.5 * working as f64).min(30.0);
        }
        self.end_lanes(tasks);
        for t in tasks.iter().filter(|t| t.column != Column::Done && !quiet(t)) {
            self.follow(t);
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
        working > 0 || self.now - self.last < 2.5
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
            change: None,
            seen: 0,
        });
        self.lanes.len() - 1
    }

    fn event(&mut self, lane: usize, kind: EvKind, text: &str) {
        // Files show only where the text has room. The rest push older labels down.
        let room = self.evs.iter().rev().find(|e| e.label && e.gone.is_none());
        let room = room.map_or(f32::INFINITY, |e| (self.pos - e.pos) as f32 + e.dy);
        let label = match kind {
            EvKind::File => room >= ROW * 1.2,
            EvKind::Back => room >= ROW,
            _ => true,
        };
        let id = self.id();
        let l = &mut self.lanes[lane];
        if kind == EvKind::File {
            l.change = Some(id);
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
        let new = t.pushed.saturating_sub(self.lanes[i].seen).min(8);
        self.lanes[i].seen = t.pushed;
        for n in if new > 0 { news(t, new) } else { Vec::new() } {
            match n {
                News::File(f) => self.event(i, EvKind::File, &f),
                News::You(s) => self.event(i, EvKind::You, &s),
                News::Other => self.lanes[i].change = None,
                News::Failed => self.fail(i),
            }
        }
        if self.lanes[i].state() != (t.column, t.need) {
            self.lanes[i].marks.push((self.pos, t.column, t.need));
            if t.column == Column::NeedsYou {
                self.event(i, EvKind::State(t.need), &t.title);
            }
        }
        for a in t.agents.iter().filter(|a| a.state == AgentState::Running) {
            let sub = self.lanes.iter().position(|l| l.task == t.id && l.agent.as_ref() == Some(&a.id));
            let Some(s) = sub else {
                let s =
                    self.new_lane(t, Some(a.id.clone()), a.description.clone(), self.free_slot(), self.lanes[i].slot);
                self.lanes[s].seen = a.steps.len();
                self.event(s, EvKind::Fork, &a.description);
                continue;
            };
            for f in a.steps.iter().skip(self.lanes[s].seen).filter_map(|l| changed_file(l)) {
                self.event(s, EvKind::File, &f);
            }
            self.lanes[s].seen = a.steps.len();
        }
    }

    fn fail(&mut self, lane: usize) {
        let change = self.lanes[lane].change.take();
        if let Some(e) = self.evs.iter_mut().rev().find(|e| Some(e.id) == change) {
            e.failed = true;
        }
    }

    fn place_labels(&mut self, k: f32) {
        let mut prev = f32::NEG_INFINITY;
        for e in self.evs.iter_mut().rev().filter(|e| e.label && e.gone.is_none()) {
            let want = (self.pos - e.pos) as f32;
            e.dy += ((prev + ROW - want).max(0.0) - e.dy) * k;
            let limit = if matches!(e.kind, EvKind::File | EvKind::Back) { 3.0 } else { 8.0 };
            if e.dy > limit * ROW {
                e.gone = Some(self.now);
                continue;
            }
            prev = want + e.dy;
        }
    }

    /// Fills the graph from the cards, so it never starts empty. The log has no times, so file
    /// changes spread between a card's start and its last change.
    fn seed(&mut self, tasks: &[&Task]) {
        *self = Graph {
            now: self.now,
            rows: self.rows,
            lane_w: self.lane_w,
            head: self.head,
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
            for n in news(t, usize::MAX).into_iter().rev() {
                if back == per {
                    break;
                }
                let (kind, s) = match n {
                    News::File(f) => (EvKind::File, f),
                    News::You(s) => (EvKind::You, s),
                    other => {
                        failed = matches!(other, News::Failed);
                        continue;
                    }
                };
                back += 1;
                items.push((end - gap * back as i64, i, kind, s, std::mem::take(&mut failed)));
            }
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
        g.tick(1.2, &[&other, &t]);
        let files: Vec<(&str, bool)> =
            g.evs.iter().filter(|e| e.kind == EvKind::File).map(|e| (e.text.as_str(), e.failed)).collect();
        assert_eq!(files, [("views/board.rs", true), ("src/app.rs", false)]);

        t.set(Column::NeedsYou, Need::Review, "ready");
        g.tick(1.3, &[&other, &t]);
        assert!(g.lane(2).is_some_and(|l| l.state().0 == Column::NeedsYou));
        t.set(Column::Done, Need::None, "ready");
        g.tick(1.4, &[&other, &t]);
        assert!(g.lane(2).is_none());
        assert_eq!(kinds(&g, 2), [EvKind::Fork, EvKind::File, EvKind::File, EvKind::State(Need::Review), EvKind::Done]);

        other.archived = true;
        g.tick(1.5, &[&t]);
        assert_eq!(kinds(&g, 1).last(), Some(&EvKind::Closed));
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
