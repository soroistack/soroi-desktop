//! The git graph: commits of all branches with their lines.

use std::path::Path;

use crate::buffer::{Buffer, Role, Span};
use crate::color::{BOLD, Rgb, Style, Theme};
use crate::editor::{Editor, Mode};
use crate::git;
use crate::key::{Code, Key};

struct Commit {
    hash: String,
    parents: Vec<String>,
    /// Hash, time, author, refs and message.
    parts: [String; 5],
}

/// One row of cells: a character and the lane that gives its colour.
type Cells = Vec<(char, usize)>;

fn put(row: &mut Cells, x: usize, c: char, lane: usize) {
    if row.len() <= x {
        row.resize(x + 1, (' ', 0));
    }
    row[x] = (c, lane);
}

/// Draws a line from the lane `at` to the lane `to`. `down` is true when `to` goes on below.
fn link(row: &mut Cells, at: usize, to: usize, down: bool) {
    let (a, b) = (at.min(to) * 2, at.max(to) * 2);
    for x in a + 1..b {
        let c = match row.get(x).map_or(' ', |c| c.0) {
            '│' | '┼' => '┼',
            '╮' | '┬' => '┬',
            '╯' | '┴' => '┴',
            _ => '─',
        };
        if row.get(x).is_none_or(|r| r.0 != c) {
            put(row, x, c, to);
        }
    }
    let end = match (to > at, down) {
        (true, true) => '╮',
        (true, false) => '╯',
        (false, true) => '╭',
        (false, false) => '╰',
    };
    let own = if to > at { '├' } else { '┤' };
    let start = match row.get(at * 2).map_or(' ', |c| c.0) {
        '├' | '┤' if row[at * 2].0 != own => '┼',
        _ => own,
    };
    put(row, at * 2, start, at);
    put(row, to * 2, end, to);
}

/// The rows of the graph: for each commit one with its dot and one with the lines to the next commit.
fn draw(commits: &[Commit]) -> Vec<(Cells, Option<usize>)> {
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut out = Vec::new();
    let bars = |lanes: &[Option<&str>]| {
        let mut row = Cells::new();
        for (i, _) in lanes.iter().enumerate().filter(|(_, l)| l.is_some()) {
            put(&mut row, i * 2, '│', i);
        }
        row
    };
    for (n, c) in commits.iter().enumerate() {
        let at = match lanes.iter().position(|l| *l == Some(&c.hash)) {
            Some(i) => i,
            None => {
                let free = lanes.iter().position(|l| l.is_none()).unwrap_or(lanes.len());
                if free == lanes.len() {
                    lanes.push(None);
                }
                lanes[free] = Some(&c.hash);
                free
            }
        };
        let mut row = bars(&lanes);
        put(&mut row, at * 2, if c.parents.len() > 1 { '○' } else { '●' }, at);
        out.push((row, Some(n)));
        lanes[at] = c.parents.first().map(String::as_str);
        // Merges open a lane for each other parent.
        let mut opened = Vec::new();
        for p in c.parents.iter().skip(1) {
            let to = match lanes.iter().position(|l| *l == Some(p)) {
                Some(i) => i,
                None => {
                    let free =
                        (0..lanes.len()).filter(|i| *i > at).find(|i| lanes[*i].is_none()).unwrap_or(lanes.len());
                    if free == lanes.len() {
                        lanes.push(None);
                    }
                    lanes[free] = Some(p);
                    free
                }
            };
            opened.push(to);
        }
        let mut row = bars(&lanes);
        for to in &opened {
            let ran = row.get(to * 2).is_some_and(|c| c.0 == '│');
            link(&mut row, at, *to, true);
            // A lane that ran past already joins from both sides.
            if ran && *to != at && !opened_new(&out, *to) {
                put(&mut row, to * 2, if *to > at { '┤' } else { '├' }, *to);
            }
        }
        // Lanes that wait for the next commit join before it.
        let next = commits.get(n + 1).map(|c| c.hash.as_str());
        let same: Vec<usize> = (0..lanes.len()).filter(|i| next.is_some() && lanes[*i] == next).collect();
        if same.len() > 1 {
            if !opened.is_empty() {
                out.push((row, Some(n)));
                row = bars(&lanes);
            }
            for i in &same[1..] {
                link(&mut row, same[0], *i, false);
                lanes[*i] = None;
            }
        }
        while lanes.last().is_some_and(|l| l.is_none()) {
            lanes.pop();
        }
        out.push((row, Some(n)));
    }
    out
}

/// The lane had no line in the row above.
fn opened_new(rows: &[(Cells, Option<usize>)], lane: usize) -> bool {
    rows.last().is_none_or(|r| r.0.get(lane * 2).is_none_or(|c| c.0 == ' '))
}

fn colour(th: &Theme, lane: usize) -> Rgb {
    [th.foam, th.rose, th.gold, th.iris, th.love, th.pine][lane % 6]
}

impl Editor {
    pub fn open_graph(&mut self) {
        let root = self.repo.as_ref().map(|r| r.root.clone()).or_else(|| git::repo(&self.cwd).map(|r| r.root));
        let Some(root) = root else { return self.error("Not in a git repository".into()) };
        let th = self.theme;
        self.spawn(move || {
            let commits = read(&root);
            let (text, spans, hashes) = lay_out(&commits, &th);
            Box::new(move |ed| {
                if commits.is_empty() {
                    return ed.say("No commits yet");
                }
                let id = ed.add_buffer(|id| Buffer::new(id, Role::Graph, "Git graph", ""));
                if let Some(b) = ed.bufs.get_mut(&id) {
                    b.text = crate::text::Text { lines: text };
                    b.spans = spans;
                    b.version += 1;
                }
                ed.graph = hashes;
                ed.focus_file_window();
                let old = ed.panel_window(Role::Graph);
                ed.show(id);
                ed.win_mut().wrap = false;
                if let Some(w) = old.filter(|w| *w != ed.win_id()) {
                    ed.close_window(w);
                }
            })
        });
    }

    pub fn graph_key(&mut self, k: Key) -> bool {
        let line = self.cur().line;
        let hash = |ed: &Editor, l: usize| ed.graph.get(l).cloned();
        match (k.code, k.char()) {
            (Code::Enter, _) => {
                let range = match self.mode {
                    Mode::Visual(_) => {
                        let (a, b) = (self.anchor.line.min(line), self.anchor.line.max(line));
                        // The older commit is further down.
                        hash(self, b).zip(hash(self, a)).map(|(from, to)| format!("{from}~1..{to}"))
                    }
                    _ => hash(self, line).map(|h| format!("{h}^!")),
                };
                self.leave_visual();
                if let Some(r) = range {
                    self.open_diff(&r);
                }
            }
            (_, Some('q')) if self.mode == Mode::Normal => {
                let alt = self.win().alt.filter(|a| self.bufs.contains_key(a));
                match alt {
                    Some(b) => self.show(b),
                    None => {
                        let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                        self.show(b);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

fn read(root: &Path) -> Vec<Commit> {
    let format = "--format=%H%x1f%P%x1f%h%x1f%ad%x1f%an%x1f%D%x1f%s";
    let args = ["log", "--all", "--topo-order", "-n", "1000", "--date=format:%H:%M:%S %d.%m.%Y", format];
    let out = git::text(root, &args).unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let mut f = l.splitn(7, '\u{1f}').map(String::from);
            let (hash, parents) = (f.next()?, f.next()?);
            let parts = [f.next()?, f.next()?, f.next()?, f.next()?, f.next()?];
            Some(Commit { hash, parents: parents.split_whitespace().map(String::from).collect(), parts })
        })
        .collect()
}

fn lay_out(commits: &[Commit], th: &Theme) -> (Vec<String>, Vec<Vec<Span>>, Vec<String>) {
    let mut text = Vec::new();
    let mut spans = Vec::new();
    let mut hashes = Vec::new();
    let mut last = usize::MAX;
    for (cells, n) in draw(commits) {
        let Some(n) = n else { continue };
        let mut s = String::from(" ");
        let mut v: Vec<Span> = Vec::new();
        let mut add = |s: &mut String, t: &str, st: Style| {
            v.push((s.len()..s.len() + t.len(), st));
            s.push_str(t);
        };
        for (c, lane) in &cells {
            add(&mut s, c.encode_utf8(&mut [0; 4]), Style::fg(colour(th, *lane)));
        }
        let [hash, time, author, refs, subject] = &commits[n].parts;
        add(&mut s, "  ", Style::default());
        if n != last {
            add(&mut s, hash, Style::fg(th.gold));
            add(&mut s, &format!("  {time}"), Style::fg(th.muted));
            add(&mut s, &format!("  {author}"), Style::fg(th.subtle));
            if !refs.is_empty() {
                add(&mut s, &format!("  {refs}"), Style::fg(th.foam).with(BOLD));
            }
        } else if hashes.len() < 2 || hashes[hashes.len() - 1] != hashes[hashes.len() - 2] {
            add(&mut s, subject, Style::fg(th.text));
        }
        last = n;
        text.push(s);
        spans.push(v);
        hashes.push(commits[n].hash.clone());
    }
    (text, spans, hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_opens_a_lane_and_closes_it() {
        let c = |h: &str, p: &str| Commit {
            hash: h.into(),
            parents: p.split_whitespace().map(String::from).collect(),
            parts: Default::default(),
        };
        let rows = draw(&[c("m", "a b"), c("b", "r"), c("a", "r"), c("r", "")]);
        let s: Vec<String> =
            rows.iter().map(|r| r.0.iter().map(|c| c.0).collect::<String>().trim_end().to_string()).collect();
        assert_eq!(s, ["○", "├─╮", "│ ●", "│ │", "● │", "├─╯", "●", ""]);
    }
}
