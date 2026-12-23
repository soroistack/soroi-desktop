//! Lays the commits out in lanes, like `git log --graph`. Commits come newest first, a page at a time.

/// A line from one row to the next, between two lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: u16,
    pub to: u16,
    pub color: u8,
    /// The line from the uncommitted changes to the commit they sit on.
    pub dashed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub lane: u16,
    pub color: u8,
    /// Lines from this row to the next one.
    pub edges: Vec<Edge>,
}

/// How many lane colors the theme gives. Color 0 is for the branch that is checked out.
pub const COLORS: u8 = 6;

struct Lane {
    /// The commit this lane runs down to.
    want: String,
    /// Where its line starts on the last row.
    from: u16,
    color: u8,
    look: Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Line,
    Dashed,
    /// Keeps the leftmost lane free for the checked-out branch until its commit comes.
    Reserved,
}

#[derive(Default)]
pub struct Graph {
    pub rows: Vec<Row>,
    /// The most lanes any row uses.
    pub width: u16,
    lanes: Vec<Option<Lane>>,
    /// Second parents that another lane already runs to: start lane, target lane, color.
    joins: Vec<(u16, u16, u8)>,
    next_color: u8,
}

impl Graph {
    /// `dirty` puts a row for uncommitted changes on top, above `head`.
    pub fn new(head: Option<&str>, dirty: bool) -> Graph {
        let mut g = Graph { next_color: 1, ..Default::default() };
        if let Some(head) = head {
            let look = if dirty { Look::Dashed } else { Look::Reserved };
            g.lanes.push(Some(Lane { want: head.into(), from: 0, color: 0, look }));
        }
        if dirty {
            g.rows.push(Row::default());
            g.width = 1;
        }
        g
    }

    pub fn push(&mut self, sha: &str, parents: &[String]) {
        let hit = self.lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.want == sha));
        let lane = hit.unwrap_or_else(|| self.free());
        self.link(sha, lane as u16);

        let color = match hit.and_then(|i| self.lanes[i].as_ref()) {
            Some(l) => l.color,
            None => self.color(),
        };
        for (i, slot) in self.lanes.iter_mut().enumerate() {
            match slot {
                Some(l) if l.want == sha => *slot = None,
                Some(l) => l.from = i as u16,
                None => {}
            }
        }
        if lane == self.lanes.len() {
            self.lanes.push(None);
        }
        let from = lane as u16;
        let line = |want: &String, color| Some(Lane { want: want.clone(), from, color, look: Look::Line });
        if let Some(p) = parents.first() {
            self.lanes[lane] = line(p, color);
        }
        for p in parents.iter().skip(1) {
            let there =
                self.lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.want == *p && l.look == Look::Line));
            match there {
                Some(i) => {
                    let c = self.lanes[i].as_ref().map_or(color, |l| l.color);
                    self.joins.push((from, i as u16, c));
                }
                None => {
                    let c = self.color();
                    let i = self.free();
                    if i == self.lanes.len() {
                        self.lanes.push(None);
                    }
                    self.lanes[i] = line(p, c);
                }
            }
        }
        while self.lanes.last().is_some_and(Option::is_none) {
            self.lanes.pop();
        }
        self.width = self.width.max(self.lanes.len() as u16).max(from + 1);
        self.rows.push(Row { lane: from, color, edges: Vec::new() });
    }

    /// Draws the lines from the last row to the row of `sha`, which goes in `lane`.
    fn link(&mut self, sha: &str, lane: u16) {
        let end = |i: usize, l: &Lane| if l.want == sha { lane } else { i as u16 };
        let mut edges: Vec<Edge> = Vec::new();
        for (i, l) in self.lanes.iter().enumerate() {
            if let Some(l) = l
                && l.look != Look::Reserved
            {
                edges.push(Edge { from: l.from, to: end(i, l), color: l.color, dashed: l.look == Look::Dashed });
            }
        }
        for (from, target, color) in self.joins.drain(..) {
            if let Some(Some(l)) = self.lanes.get(target as usize) {
                edges.push(Edge { from, to: end(target as usize, l), color, dashed: false });
            }
        }
        if let Some(last) = self.rows.last_mut() {
            last.edges = edges;
        }
    }

    fn free(&self) -> usize {
        self.lanes.iter().position(Option::is_none).unwrap_or(self.lanes.len())
    }

    /// The next color that no open lane uses, or just the next one when all are in use.
    fn color(&mut self) -> u8 {
        let used = |c: u8| self.lanes.iter().flatten().any(|l| l.color == c);
        let after = |n: u8| (self.next_color - 1 + n) % (COLORS - 1) + 1;
        let c = (0..COLORS - 1).map(after).find(|c| !used(*c)).unwrap_or(self.next_color);
        self.next_color = c % (COLORS - 1) + 1;
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(head: &str, dirty: bool, log: &[(&str, &[&str])]) -> Graph {
        let mut g = Graph::new(Some(head), dirty);
        for (sha, parents) in log {
            g.push(sha, &parents.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        }
        g
    }

    fn ends(r: &Row) -> Vec<(u16, u16)> {
        r.edges.iter().map(|e| (e.from, e.to)).collect()
    }

    #[test]
    fn a_merge_opens_a_lane_and_the_fork_closes_it() {
        // m merges b into a. Both start at r.
        let g = graph("m", false, &[("m", &["a", "b"]), ("b", &["r"]), ("a", &["r"]), ("r", &[])]);
        assert_eq!(g.rows.iter().map(|r| r.lane).collect::<Vec<_>>(), [0, 1, 0, 0]);
        assert_eq!(ends(&g.rows[0]), [(0, 0), (0, 1)]);
        assert_eq!(ends(&g.rows[1]), [(0, 0), (1, 1)]);
        assert_eq!(ends(&g.rows[2]), [(0, 0), (1, 0)]);
        assert!(g.rows[3].edges.is_empty());
        assert_eq!(g.width, 2);
        assert_ne!(g.rows[0].color, g.rows[1].color);
    }

    #[test]
    fn the_checked_out_branch_keeps_the_left_lane() {
        // x is newer than the checked-out h and sits on it.
        let g = graph("h", false, &[("x", &["h"]), ("h", &["r"]), ("r", &[])]);
        assert_eq!(g.rows.iter().map(|r| r.lane).collect::<Vec<_>>(), [1, 0, 0]);
        // No line comes down the empty left lane before h.
        assert_eq!(ends(&g.rows[0]), [(1, 0)]);
    }

    #[test]
    fn uncommitted_changes_hang_on_head_with_a_dashed_line() {
        let g = graph("h", true, &[("x", &["h"]), ("h", &[])]);
        assert_eq!(g.rows.len(), 3);
        assert_eq!(g.rows[0].edges, [Edge { from: 0, to: 0, color: 0, dashed: true }]);
        assert_eq!(ends(&g.rows[1]), [(0, 0), (1, 0)]);
    }

    #[test]
    fn a_second_parent_joins_a_lane_that_already_runs_to_it() {
        // Both p and q run to b when q merges it.
        let g = graph("q", false, &[("p", &["b"]), ("q", &["a", "b"]), ("a", &["b"]), ("b", &[])]);
        assert_eq!(ends(&g.rows[1]), [(0, 0), (1, 1), (0, 1)]);
        assert_eq!(g.width, 2);
    }
}
