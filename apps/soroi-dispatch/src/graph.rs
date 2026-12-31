//! The live graph's state: every open task is a branch, each tool call is a dot on it, and a done task merges
//! into main.

use std::collections::BTreeSet;

use crate::format;
use crate::model::{AgentState, Column, Kind, Need, Task};

/// The height of a row. Every event takes one, and positions on the graph count in the same points.
pub const ROW: f32 = 21.0;
/// The position of a start that is long past the bottom.
const LONG_AGO: f64 = -1e7;
/// The branch of a chat with no news for this many seconds ends. It forks again when the chat goes on.
const QUIET: i64 = 3600;
/// The same for a chat that waits for you.
const WAITING: i64 = 300;
/// Seconds the top of a quiet lane takes to fade out.
pub const FADE: f64 = 1.2;
/// The most rows one sub-agent adds at once.
const BURST: usize = 40;
/// The slowest a script's row counts up to its new tool calls, in calls per second.
const COUNT: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EvKind {
    /// A task or a sub-agent started.
    Fork,
    /// Claude changed a file.
    File,
    /// Any other tool call, like a read or a command.
    Call,
    /// Code Mode scripts in a row. The row counts their tool calls.
    Script,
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
    /// The tools a script called, oldest first.
    pub calls: Vec<String>,
    /// How many of `calls` the row has counted so far.
    pub counted: f32,
    /// When the last call came in.
    pub grown: f64,
}

impl Ev {
    /// The calls the row shows now. It counts up to new ones one by one.
    pub fn shown(&self) -> &[String] {
        &self.calls[..(self.counted.ceil() as usize).max(1).min(self.calls.len())]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndKind {
    Merged,
    Closed,
    /// No news for a while. The lane stops at its last row.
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
    /// The row that counts the script calls that come next.
    script: Option<u64>,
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
    /// Where the newest row is.
    pub tail: f64,
    /// The position at the top. It glides to `tail`, so a new row pushes the old ones down.
    pub pos: f64,
    pub lanes: Vec<Lane>,
    pub evs: Vec<Ev>,
    /// Lights that run down main after a merge: position and time.
    pub pulses: Vec<(f64, f64)>,
    /// How many rows fit. The view sets it.
    pub rows: usize,
    pub lane_w: f32,
    /// Your dot: where it was, the lane it goes to (0: main) and since when.
    pub head: (f32, u64, f64),
    /// The frame that drew it last.
    pub shown: u64,
    ids: u64,
    started: bool,
}

enum News {
    Tool(EvKind, String),
    Script(String),
    Failed,
    You(String),
    /// Claude wrote a message, so its next script gets a row of its own.
    Said,
}

/// A row a card's log had before Dispatch started.
struct Row {
    kind: EvKind,
    text: String,
    failed: bool,
    calls: Vec<String>,
}

impl Row {
    fn new(kind: EvKind, text: String) -> Row {
        Row { kind, text, failed: false, calls: Vec::new() }
    }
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
            Kind::Tool => Some(tool_call(s)).map(|(k, s)| News::Tool(k, s)),
            Kind::Script => Some(News::Script(tool_name(s.split("  ").next().unwrap_or(s)))),
            Kind::Error => Some(News::Failed),
            Kind::You => s.lines().find(|l| !l.trim().is_empty()).map(|l| News::You(format::line(l.trim(), 160))),
            Kind::Claude => Some(News::Said),
            Kind::Note | Kind::Outcome => None,
        })
        .collect();
    v.reverse();
    v
}

/// `mcp__rove__open_tab` as `open tab`.
fn tool_name(tool: &str) -> String {
    tool.rsplit("__").next().unwrap_or(tool).replace('_', " ")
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
        _ => format!("{} {rest}", tool_name(tool)),
    };
    (EvKind::Call, format::line(text.trim(), 160))
}

fn quiet(t: &Task) -> bool {
    let (since, limit) = match t.column {
        Column::NeedsYou => (t.entered, WAITING),
        _ => (t.updated.max(t.entered), QUIET),
    };
    format::now() - since > limit && t.running_agents() == 0
}

/// What the labels call a task: its ticket, or the start of its title.
fn name(t: &Task) -> String {
    if t.ticket.is_empty() { t.title.clone() } else { t.ticket.clone() }
}

impl Graph {
    /// Takes in what changed on the board since the last frame. Each change adds a row. With no change the
    /// graph stands still.
    pub fn tick(&mut self, now: f64, tasks: &[&Task]) {
        let dt = (now - self.now).clamp(0.0, 0.1);
        self.now = now;
        if !self.started {
            self.seed(tasks);
            return;
        }
        for t in tasks.iter().filter(|t| t.column != Column::Done && !quiet(t)) {
            self.follow(t);
        }
        self.end_lanes(tasks);
        self.pos += (self.tail - self.pos) * (1.0 - (-dt * 9.0).exp());
        if self.tail - self.pos < 0.1 {
            self.pos = self.tail;
        }
        for l in &mut self.lanes {
            l.at += (l.slot as f32 - l.at) * (1.0 - (-dt as f32 * 6.0).exp());
        }
        let bottom = self.pos - (self.rows as f64 + 2.0) * ROW as f64;
        let lanes = self.lanes.len();
        self.lanes.retain(|l| {
            let fades = |e: &End| e.kind == EndKind::Quiet && now - e.time < FADE;
            l.end.as_ref().is_none_or(|e| e.pos > bottom || fades(e))
        });
        let lanes_left = &self.lanes;
        self.evs.retain(|e| e.pos > bottom && lanes_left.iter().any(|l| l.key == e.lane));
        if self.lanes.len() < lanes {
            self.pack();
        }
        self.pulses.retain(|p| now - p.1 < 1.6);
        for e in &mut self.evs {
            let all = e.calls.len() as f32;
            e.counted = (e.counted + ((all - e.counted) * 1.5).max(COUNT) * dt as f32).min(all);
        }
    }

    /// Something on the graph still glides, fades or lights up.
    pub fn moving(&self) -> bool {
        let fades = |l: &Lane| l.end.as_ref().is_some_and(|e| e.kind == EndKind::Quiet && self.now - e.time < FADE);
        self.pos != self.tail
            || self.evs.iter().any(|e| self.now - e.grown < 4.0 || e.counted < e.calls.len() as f32)
            || self.lanes.iter().any(|l| fades(l) || (l.at - l.slot as f32).abs() > 0.02)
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

    /// The first slot that is empty at the top. An ended lane leaves its slot to the next one.
    fn free_slot(&self) -> usize {
        let left = |e: &End| e.pos < self.tail && (e.kind != EndKind::Quiet || self.now - e.time > FADE);
        let used = |s: usize| self.lanes.iter().any(|l| l.slot == s && !l.end.as_ref().is_some_and(left));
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
            born: LONG_AGO,
            born_time: self.now,
            end: None,
            marks: vec![(LONG_AGO, Column::Working, Need::None)],
            call: None,
            script: None,
            seen: 0,
        });
        self.lanes.len() - 1
    }

    /// Adds a row on top.
    fn event(&mut self, lane: usize, kind: EvKind, text: &str) {
        self.tail += ROW as f64;
        let id = self.id();
        let l = &mut self.lanes[lane];
        l.script = None;
        match kind {
            EvKind::Fork => l.born = self.tail,
            EvKind::File | EvKind::Call => l.call = Some(id),
            EvKind::Script => (l.call, l.script) = (Some(id), Some(id)),
            _ => {}
        }
        self.evs.push(Ev {
            id,
            time: self.now,
            pos: self.tail,
            lane: l.key,
            task: l.task,
            kind,
            text: text.to_string(),
            failed: false,
            calls: Vec::new(),
            counted: 0.0,
            grown: self.now,
        });
    }

    /// Counts a script's call on the lane's script row, or starts one.
    fn script(&mut self, lane: usize, tool: String) {
        let row = self.lanes[lane].script;
        if !self.evs.iter().any(|e| Some(e.id) == row) {
            self.event(lane, EvKind::Script, "");
        }
        let row = self.lanes[lane].script;
        if let Some(e) = self.evs.iter_mut().rev().find(|e| Some(e.id) == row) {
            e.calls.push(tool);
            e.grown = self.now;
        }
    }

    /// Ends a lane at its last row.
    fn end_quiet(&mut self, lane: usize, time: f64) {
        let l = &mut self.lanes[lane];
        let pos = self.evs.iter().rev().find(|e| e.lane == l.key).map_or(LONG_AGO, |e| e.pos);
        l.end = Some(End { kind: EndKind::Quiet, pos, time, to: 0 });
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
                self.end_quiet(i, self.now);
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
            self.lanes[i].end = Some(End { kind: end, pos: self.tail, time: self.now, to });
            if kind == EvKind::Done {
                self.pulses.push((self.tail, self.now));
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
        let new = t.pushed.saturating_sub(self.lanes[i].seen);
        self.lanes[i].seen = t.pushed;
        for n in if new > 0 { news(t, new) } else { Vec::new() } {
            match n {
                News::Tool(kind, s) => self.event(i, kind, &s),
                News::Script(s) => self.script(i, s),
                News::Said => self.lanes[i].script = None,
                News::You(s) => self.event(i, EvKind::You, &s),
                News::Failed => self.fail(i),
            }
        }
        if self.lanes[i].state() != (t.column, t.need) {
            if t.column == Column::NeedsYou {
                self.event(i, EvKind::State(t.need), &t.title);
            }
            self.lanes[i].marks.push((self.tail, t.column, t.need));
        }
        for a in &t.agents {
            let sub = |l: &Lane| l.task == t.id && l.agent.as_ref() == Some(&a.id) && l.end.is_none();
            if let Some(s) = self.lanes.iter().position(sub) {
                let skip = self.lanes[s].seen.max(a.steps.len().saturating_sub(BURST));
                for (kind, text) in a.steps.iter().skip(skip).map(|l| tool_call(l)) {
                    self.event(s, kind, &text);
                }
                self.lanes[s].seen = a.steps.len();
            } else if a.state == AgentState::Running {
                let s =
                    self.new_lane(t, Some(a.id.clone()), a.description.clone(), self.free_slot(), self.lanes[i].slot);
                self.lanes[s].seen = a.steps.len();
                self.event(s, EvKind::Fork, &a.description);
            }
        }
    }

    /// Marks the lane's last tool call as failed.
    fn fail(&mut self, lane: usize) {
        let call = self.lanes[lane].call;
        if let Some(e) = self.evs.iter_mut().rev().find(|e| Some(e.id) == call) {
            e.failed = true;
        }
    }

    /// Fills the graph from the cards, so it never starts empty. The log has no times, so a card's rows
    /// spread between its start and its last change, at most 40 seconds apart.
    fn seed(&mut self, tasks: &[&Task]) {
        self.started = true;
        let mut items: Vec<(i64, usize, Row)> = Vec::new();
        let mut open_script = vec![false; tasks.len()];
        for (n, t) in tasks.iter().enumerate() {
            let end = if t.column == Column::Working { t.updated } else { t.entered };
            let mut rows: Vec<Row> = Vec::new();
            let mut open = false;
            for x in news(t, usize::MAX) {
                let more = std::mem::replace(&mut open, matches!(x, News::Script(_)));
                match x {
                    News::Failed => {
                        open = more;
                        if let Some(r) = rows.iter_mut().rev().find(|r| r.kind != EvKind::You) {
                            r.failed = true;
                        }
                    }
                    News::Said => {}
                    News::Tool(kind, s) => rows.push(Row::new(kind, s)),
                    News::You(s) => rows.push(Row::new(EvKind::You, s)),
                    News::Script(tool) => {
                        if !more {
                            rows.push(Row::new(EvKind::Script, String::new()));
                        }
                        if let Some(r) = rows.last_mut() {
                            r.calls.push(tool);
                        }
                    }
                }
            }
            open_script[n] = open;
            rows.drain(..rows.len().saturating_sub(self.rows));
            let gap = ((end - t.created) / (rows.len() as i64 + 1)).clamp(0, 40);
            items.push((t.created.min(end), n, Row::new(EvKind::Fork, t.title.clone())));
            let count = rows.len();
            for (i, r) in rows.into_iter().enumerate() {
                items.push((end - gap * (count - i) as i64, n, r));
            }
            match t.column {
                Column::Working => {}
                Column::NeedsYou => items.push((end, n, Row::new(EvKind::State(t.need), t.title.clone()))),
                Column::Done => items.push((end, n, Row::new(EvKind::Done, t.title.clone()))),
            }
        }
        items.sort_by_key(|x| x.0);
        items.drain(..items.len().saturating_sub(self.rows));

        let past = self.now - 60.0;
        let open = |t: &Task| t.column != Column::Done && !quiet(t);
        let mut lanes = vec![None; tasks.len()];
        for (n, t) in tasks.iter().enumerate() {
            if open(t) || items.iter().any(|x| x.1 == n) {
                let i = self.new_lane(t, None, name(t), 0, 0);
                let l = &mut self.lanes[i];
                (l.born_time, l.seen) = (past, t.pushed);
                if t.column == Column::NeedsYou {
                    l.marks[0] = (LONG_AGO, t.column, t.need);
                }
                lanes[n] = Some(i);
            }
        }
        self.tail = self.pos - items.len() as f64 * ROW as f64;
        for (_, n, row) in items {
            let Some(i) = lanes[n] else { continue };
            self.event(i, row.kind, &row.text);
            if let Some(e) = self.evs.last_mut() {
                (e.time, e.grown, e.failed) = (past, past, row.failed);
                (e.counted, e.calls) = (row.calls.len() as f32, row.calls);
            }
            let l = &mut self.lanes[i];
            if !open_script[n] {
                l.script = None;
            }
            match row.kind {
                EvKind::State(need) => {
                    l.marks = vec![(LONG_AGO, Column::Working, Need::None), (self.tail, Column::NeedsYou, need)];
                }
                EvKind::Done => l.end = Some(End { kind: EndKind::Merged, pos: self.tail, time: past, to: 0 }),
                _ => {}
            }
        }
        for (n, t) in tasks.iter().enumerate() {
            if let Some(i) = lanes[n].filter(|_| t.column != Column::Done && quiet(t)) {
                self.end_quiet(i, past);
            }
        }
        // Lanes that end before another one forks share its slot. Open lanes sit closest to main.
        let end = |l: &Lane| l.end.as_ref().map_or(f64::INFINITY, |e| e.pos);
        self.lanes.sort_by(|a, b| a.born.total_cmp(&b.born).then(end(b).total_cmp(&end(a))));
        let mut ends: Vec<f64> = Vec::new();
        for l in &mut self.lanes {
            let s = ends.iter().position(|e| e + (ROW as f64) < l.born).unwrap_or(ends.len());
            if s == ends.len() {
                ends.push(0.0);
            }
            ends[s] = end(l);
            (l.slot, l.at) = (s + 1, (s + 1) as f32);
        }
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
        t.push(Kind::Tool, "Bash  cd /tmp && cargo test");
        t.push(Kind::Tool, "Edit  src/views/board.rs");
        t.push(Kind::Error, "String to replace not found");
        t.push(Kind::Tool, "Edit  src/app.rs");
        t.push(Kind::Tool, "Bash  cargo test");
        t.push(Kind::Error, "Exit code 1");
        run(&mut g, &[&other, &t]);
        assert!(g.evs.windows(2).all(|w| w[1].pos - w[0].pos == ROW as f64));
        let calls = g.evs.iter().filter(|e| matches!(e.kind, EvKind::File | EvKind::Call));
        let calls: Vec<(&str, bool)> = calls.map(|e| (e.text.as_str(), e.failed)).collect();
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
    fn only_news_moves_the_graph() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let mut t = task(1, Column::Working, Need::None);
        g.tick(1.0, &[&t]);
        run(&mut g, &[&t]);
        let at = g.pos;
        run(&mut g, &[&t]);
        assert_eq!(g.pos, at);
        t.push(Kind::Tool, "Read  src/a.rs");
        t.push(Kind::Tool, "Read  src/b.rs");
        g.tick(g.now + 20.0, &[&t]);
        run(&mut g, &[&t]);
        assert_eq!(g.pos - at, 2.0 * ROW as f64);
        assert!(kinds(&g, 1).ends_with(&[EvKind::Call, EvKind::Call]));
    }

    #[test]
    fn scripts_in_a_row_are_one_row_that_counts_up() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let mut t = task(1, Column::Working, Need::None);
        g.tick(1.0, &[&t]);
        for i in 0..12 {
            t.push_script(if i % 3 == 0 { "Edit  src/app.rs" } else { "mcp__rove__open_tab  x" });
        }
        let mut seen = Vec::new();
        for _ in 0..80 {
            g.tick(g.now + 0.03, &[&t]);
            seen.extend(g.evs.last().map(|e| e.shown().len()));
        }
        seen.dedup();
        assert_eq!(seen, (1..=12).collect::<Vec<_>>());

        t.push(Kind::Error, "Exit code 1");
        t.push_script("Bash  cargo test");
        run(&mut g, &[&t]);
        assert_eq!(kinds(&g, 1), [EvKind::Fork, EvKind::Script]);
        assert!(g.evs.last().is_some_and(|e| e.failed && e.shown().len() == 13));

        let mut restarted = Graph { rows: 40, ..Default::default() };
        restarted.tick(1.0, &[&t]);
        for g in [&mut g, &mut restarted] {
            assert_eq!(g.evs.last().map(|e| e.shown().len()), Some(13));
        }
        t.push_script("Bash  cargo test");
        run(&mut restarted, &[&t]);
        assert_eq!(restarted.evs.last().map(|e| e.shown().len()), Some(14));
        t.push(Kind::Claude, "Now the tests.");
        t.push_script("Bash  cargo test");
        run(&mut restarted, &[&t]);
        assert!(kinds(&restarted, 1).ends_with(&[EvKind::Script, EvKind::Script]));
    }

    #[test]
    fn a_restart_fills_the_graph_from_the_logs() {
        let mut done = task(1, Column::Done, Need::None);
        let mut old = task(2, Column::NeedsYou, Need::Review);
        for t in [&mut done, &mut old] {
            (0..30).for_each(|_| t.push(Kind::Tool, "Edit  src/app.rs"));
        }
        for at in [&mut old.created, &mut old.updated, &mut old.entered] {
            *at -= 2 * QUIET;
        }
        let mut g = Graph { rows: 40, ..Default::default() };
        g.tick(1.0, &[&done, &old]);
        assert_eq!((g.evs.len(), g.evs.last().map(|e| e.pos)), (40, Some(g.pos)));
        assert!(g.lanes.iter().all(|l| l.end.is_some()));
    }

    #[test]
    fn a_quiet_chat_ends_and_forks_again() {
        let mut g = Graph { rows: 40, ..Default::default() };
        let (mut a, b) = (task(1, Column::NeedsYou, Need::Question), task(2, Column::NeedsYou, Need::Question));
        g.tick(1.0, &[&a, &b]);
        a.entered -= WAITING + 1;
        g.tick(1.1, &[&a, &b]);
        assert!(g.lane(1).is_none());
        g.tick(1.2 + FADE, &[&a, &b]);
        let before = kinds(&g, 1);
        assert_eq!(before.last(), Some(&EvKind::State(Need::Question)));

        a.set(Column::Working, Need::None, "");
        g.tick(1.3 + FADE, &[&a, &b]);
        assert!(g.lane(1).is_some());
        assert_eq!(kinds(&g, 1), [before, vec![EvKind::Fork]].concat());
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
