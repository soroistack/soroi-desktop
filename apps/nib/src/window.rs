//! Windows, splits and tabs, and which part of a file each window shows.

use crate::buffer::{BufId, Buffer, Role};
use crate::diffview::DiffView;
use crate::editor::Editor;
use crate::grid::Rect;
use crate::text::{Pos, from_vis, last_col, pos, to_vis};

pub type WinId = usize;

pub struct Window {
    pub id: WinId,
    pub buf: BufId,
    pub cur: Pos,
    /// The screen column `j` and `k` keep. `usize::MAX` after `$`.
    pub want: usize,
    pub top: usize,
    /// Columns scrolled to the side when lines do not wrap.
    pub left: usize,
    pub rect: Rect,
    pub jumps: Vec<(BufId, Pos)>,
    pub jump_at: usize,
    /// The file before this one.
    pub alt: Option<BufId>,
    pub wrap: bool,
    /// A fixed width, for the panels.
    pub fixed: Option<usize>,
    /// The hunk that shows its old lines in the text.
    pub inline: Option<crate::git::Hunk>,
    /// Which side of the diff this is: 0 old, 1 new.
    pub side: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(WinId),
    /// `across` puts the parts side by side. Each part has a weight.
    Split {
        across: bool,
        parts: Vec<(Node, f32)>,
    },
}

impl Node {
    pub fn leaves(&self, out: &mut Vec<WinId>) {
        match self {
            Node::Leaf(w) => out.push(*w),
            Node::Split { parts, .. } => parts.iter().for_each(|(n, _)| n.leaves(out)),
        }
    }

    /// Puts `new` next to `at`.
    fn insert(&mut self, at: WinId, new: Node, across: bool, before: bool) -> bool {
        match self {
            Node::Leaf(w) if *w == at => {
                let old = (Node::Leaf(at), 1.0);
                let parts = if before { vec![(new, 1.0), old] } else { vec![old, (new, 1.0)] };
                *self = Node::Split { across, parts };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { across: a, parts } => {
                if *a == across
                    && let Some(i) = parts.iter().position(|p| p.0 == Node::Leaf(at))
                {
                    let w = parts[i].1 / 2.0;
                    parts[i].1 = w;
                    parts.insert(if before { i } else { i + 1 }, (new, w));
                    return true;
                }
                parts.iter_mut().any(|p| p.0.insert(at, new.clone(), across, before))
            }
        }
    }

    /// Removes a window and joins splits with one part left.
    fn remove(&mut self, at: WinId) {
        let Node::Split { parts, .. } = self else { return };
        parts.retain(|p| p.0 != Node::Leaf(at));
        parts.iter_mut().for_each(|p| p.0.remove(at));
        parts.retain(|p| !matches!(&p.0, Node::Split { parts, .. } if parts.is_empty()));
        if parts.len() == 1 {
            *self = parts.remove(0).0;
        }
    }

    fn even(&mut self) {
        if let Node::Split { parts, .. } = self {
            parts.iter_mut().for_each(|p| {
                p.1 = 1.0;
                p.0.even();
            });
        }
    }

    /// Moves the line after the part that holds `at`. `ends` gives where a window starts and ends.
    fn shift(&mut self, at: WinId, across: bool, by: f32, ends: &dyn Fn(WinId) -> (usize, usize)) -> bool {
        let Node::Split { across: a, parts } = self else { return false };
        if parts.iter_mut().any(|p| p.0.shift(at, across, by, ends)) {
            return true;
        }
        let leaves = |n: &Node| {
            let mut v = Vec::new();
            n.leaves(&mut v);
            v
        };
        let Some(i) = parts.iter().position(|p| leaves(&p.0).contains(&at)) else { return false };
        if *a != across || i + 1 == parts.len() {
            return false;
        }
        let size = |n: &Node| {
            let v: Vec<(usize, usize)> = leaves(n).into_iter().map(ends).collect();
            let (from, to) = (v.iter().map(|e| e.0).min(), v.iter().map(|e| e.1).max());
            (to.unwrap_or(0) - from.unwrap_or(0)) as f32
        };
        let (x, y) = (size(&parts[i].0), size(&parts[i + 1].0));
        let whole = parts[i].1 + parts[i + 1].1;
        let new = ((x + by) / (x + y).max(1.0)).clamp(0.05, 0.95);
        (parts[i].1, parts[i + 1].1) = (whole * new, whole * (1.0 - new));
        true
    }

    /// Grows the part that holds `at` in the nearest split of that direction.
    fn grow(&mut self, at: WinId, across: bool, by: f32) -> bool {
        let Node::Split { across: a, parts } = self else { return false };
        if parts.iter_mut().any(|p| p.0.grow(at, across, by)) {
            return true;
        }
        let i = parts.iter().position(|p| {
            let mut v = Vec::new();
            p.0.leaves(&mut v);
            v.contains(&at)
        });
        match i {
            Some(i) if *a == across && parts.len() > 1 => {
                let total: f32 = parts.iter().map(|p| p.1).sum();
                parts[i].1 = (parts[i].1 + total * by).clamp(total * 0.05, total * 5.0);
                true
            }
            _ => false,
        }
    }
}

pub struct Tab {
    pub root: Node,
    pub focus: WinId,
    pub prev: WinId,
    pub diff: Option<DiffView>,
}

impl Tab {
    pub fn new(root: Node, focus: WinId) -> Tab {
        Tab { root, focus, prev: focus, diff: None }
    }
    pub fn windows(&self) -> Vec<WinId> {
        let mut v = Vec::new();
        self.root.leaves(&mut v);
        v
    }
}

/// The columns of the blame text.
pub const BLAME: usize = 34;

/// The columns left of the text: signs and line numbers.
pub fn gutter(b: &Buffer) -> usize {
    match b.role {
        Role::File | Role::Scratch => {
            let blame = if b.blame.is_some() { BLAME } else { 0 };
            blame + 2 + b.text.len().to_string().len().max(3) + 1
        }
        // A little air at the edge.
        Role::Graph | Role::List | Role::Terminal => 1,
        Role::Tree | Role::DiffFiles => 0,
    }
}

impl Editor {
    pub fn add_window(&mut self, buf: BufId) -> WinId {
        let id = self.next_win;
        self.next_win += 1;
        let w = Window {
            id,
            buf,
            cur: Pos::default(),
            want: 0,
            top: 0,
            left: 0,
            rect: Rect::default(),
            jumps: Vec::new(),
            jump_at: 0,
            alt: None,
            wrap: self.settings.wrap,
            fixed: None,
            inline: None,
            side: None,
        };
        self.wins.insert(id, w);
        id
    }

    pub fn layout(&mut self) {
        let area = Rect::new(0, 0, self.size.0, self.size.1.max(1));
        let root = self.tabs[self.tab].root.clone();
        self.place(&root, area);
    }

    fn place(&mut self, n: &Node, r: Rect) {
        let (across, parts) = match n {
            Node::Leaf(w) => {
                if let Some(w) = self.wins.get_mut(w) {
                    w.rect = r;
                }
                return;
            }
            Node::Split { across, parts } => (*across, parts),
        };
        let gaps = parts.len() - 1;
        let room = (if across { r.w } else { r.h }).saturating_sub(gaps);
        let fixed = |n: &Node| match n {
            Node::Leaf(w) if across => self.wins.get(w).and_then(|w| w.fixed).map(|f| f.min(room / 2)),
            _ => None,
        };
        let taken: usize = parts.iter().filter_map(|p| fixed(&p.0)).sum();
        let weights: f32 = parts.iter().filter(|p| fixed(&p.0).is_none()).map(|p| p.1).sum();
        let mut sizes: Vec<usize> = parts
            .iter()
            .map(|p| fixed(&p.0).unwrap_or(((room - taken) as f32 * p.1 / weights.max(0.001)) as usize))
            .collect();
        // Rounding leaves some columns over. They go to the first parts that can grow.
        let mut over = room.saturating_sub(sizes.iter().sum());
        for (i, p) in parts.iter().enumerate() {
            if over > 0 && fixed(&p.0).is_none() {
                sizes[i] += 1;
                over -= 1;
            }
        }
        let mut at = if across { r.x } else { r.y };
        for (p, s) in parts.iter().zip(sizes) {
            let sub = if across { Rect::new(at, r.y, s, r.h) } else { Rect::new(r.x, at, r.w, s) };
            self.place(&p.0, sub);
            at += s + 1;
        }
    }

    pub fn focus(&mut self, w: WinId) {
        let t = &mut self.tabs[self.tab];
        if t.focus == w || !t.windows().contains(&w) {
            return;
        }
        let old = t.focus;
        t.prev = old;
        t.focus = w;
        let left = self.wins[&old].buf;
        if left != self.wins[&w].buf {
            self.autosave(left);
        }
        self.clock += 1;
        let clock = self.clock;
        self.buf_mut().used = clock;
        self.completion = None;
        self.tree_follow();
    }

    pub fn split(&mut self, across: bool) -> WinId {
        let old = self.win_id();
        let buf = self.buf_id();
        let id = self.add_window(buf);
        let (cur, want, top) = (self.win().cur, self.win().want, self.win().top);
        if let Some(w) = self.wins.get_mut(&id) {
            (w.cur, w.want, w.top) = (cur, want, top);
        }
        self.tabs[self.tab].root.insert(old, Node::Leaf(id), across, false);
        self.layout();
        self.focus(id);
        id
    }

    /// Puts a panel at an edge of the tab.
    pub fn dock(&mut self, id: WinId, left: bool) {
        let t = &mut self.tabs[self.tab];
        let root = std::mem::replace(&mut t.root, Node::Leaf(id));
        t.root = if left {
            Node::Split { across: true, parts: vec![(Node::Leaf(id), 1.0), (root, 1.0)] }
        } else {
            Node::Split { across: false, parts: vec![(root, 3.0), (Node::Leaf(id), 1.0)] }
        };
        self.layout();
    }

    /// Closes a window. The last window of a tab closes the tab, the last tab quits.
    pub fn close_window(&mut self, id: WinId) {
        let Some(ti) = self.tabs.iter().position(|t| t.windows().contains(&id)) else { return };
        if self.wins[&id].side.is_some() && self.tabs[ti].diff.is_some() {
            return self.leave_diff();
        }
        let left = self.tabs[ti].windows();
        // The tree alone keeps nothing open.
        let others = left.iter().filter(|w| **w != id && self.wins[w].fixed.is_none()).count();
        if others == 0 && self.wins[&id].fixed.is_none() {
            if self.tabs.len() == 1 {
                self.quit = true;
                return;
            }
            self.close_tab(ti);
            return;
        }
        let near = self.neighbor(id);
        let t = &mut self.tabs[ti];
        t.root.remove(id);
        if t.focus == id {
            let prev = t.prev;
            let back = t.windows().contains(&prev) && self.wins[&prev].fixed.is_none();
            let next = if back { prev } else { near.unwrap_or_else(|| self.tabs[ti].windows()[0]) };
            self.tabs[ti].focus = next;
        }
        let buf = self.wins.remove(&id).map(|w| w.buf);
        self.forget_panel(buf);
        self.layout();
    }

    fn neighbor(&self, id: WinId) -> Option<WinId> {
        "hkjl".chars().find_map(|d| self.beside(id, d)).filter(|w| self.wins[w].fixed.is_none())
    }

    fn forget_panel(&mut self, buf: Option<BufId>) {
        if let Some(b) = buf.filter(|b| self.bufs.get(b).is_some_and(|b| !b.is_file())) {
            self.drop_empty(b);
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if self.tabs.len() == 1 {
            self.quit = true;
            return;
        }
        let t = self.tabs.remove(i);
        for w in t.windows() {
            let buf = self.wins.remove(&w).map(|w| w.buf);
            self.forget_panel(buf);
        }
        let back = if self.last_tab > i { self.last_tab - 1 } else { self.last_tab };
        self.tab = if self.tab == i { back.min(self.tabs.len() - 1) } else { self.tab - (self.tab > i) as usize };
        self.last_tab = back.min(self.tabs.len() - 1);
        self.layout();
        self.fix_cursors();
    }

    pub fn new_tab(&mut self, buf: BufId) -> WinId {
        let id = self.add_window(buf);
        self.tabs.insert(self.tab + 1, Tab::new(Node::Leaf(id), id));
        self.go_tab(self.tab + 1);
        id
    }

    pub fn go_tab(&mut self, i: usize) {
        if i < self.tabs.len() && i != self.tab {
            let id = self.buf_id();
            self.autosave(id);
            if self.diff().is_some() {
                self.last_tab = i;
                return self.leave_diff();
            }
            self.last_tab = self.tab;
            self.tab = i;
            self.layout();
            self.fix_cursors();
        }
    }

    /// The window next to another one.
    pub fn beside(&self, id: WinId, dir: char) -> Option<WinId> {
        let r = self.wins[&id].rect;
        let c = self.wins[&id].cur;
        let row = r.y + c.line.saturating_sub(self.wins[&id].top).min(r.h.saturating_sub(1));
        let hit = |x: isize, y: isize| {
            let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
            self.tabs[self.tab].windows().into_iter().find(|w| self.wins[w].rect.has(x, y))
        };
        let (x, y, w, h) = (r.x as isize, r.y as isize, r.w as isize, r.h as isize);
        match dir {
            'h' => hit(x - 2, row as isize),
            'l' => hit(x + w + 1, row as isize),
            'k' => hit(x, y - 2),
            _ => hit(x, y + h + 1),
        }
    }

    pub fn window_key(&mut self, k: char, count: Option<usize>) {
        let me = self.win_id();
        match k {
            'h' | 'j' | 'k' | 'l' => {
                let empty_side = |w: &WinId| self.wins[w].side.is_some() && self.wins[w].fixed.is_some();
                let mut to = self.beside(me, k);
                while let Some(w) = to.filter(empty_side) {
                    to = self.beside(w, k);
                }
                if let Some(w) = to {
                    self.focus(w);
                }
            }
            'w' => {
                let v = self.tabs[self.tab].windows();
                let i = v.iter().position(|w| *w == me).unwrap_or(0);
                self.focus(count.map_or(v[(i + 1) % v.len()], |c| v[(c - 1).min(v.len() - 1)]));
            }
            'p' => self.focus(self.tabs[self.tab].prev),
            's' | 'v' => drop(self.split(k == 'v')),
            'c' | 'q' => self.command("quit"),
            'o' if self.win().side.is_some() => self.open_diff_file(),
            // A panel does not stay alone.
            'o' if self.win().fixed.is_none() => {
                for w in self.tabs[self.tab].windows() {
                    if w != me {
                        self.close_window(w);
                    }
                }
                self.tabs[self.tab].focus = me;
            }
            'x' => {
                let v = self.tabs[self.tab].windows();
                let i = v.iter().position(|w| *w == me).unwrap_or(0);
                let other = if i + 1 < v.len() { v[i + 1] } else { v[i.saturating_sub(1)] };
                self.swap(me, other);
            }
            'T' if self.tabs[self.tab].windows().len() > 1 && self.diff().is_none() => {
                let (buf, cur, top) = (self.buf_id(), self.cur(), self.win().top);
                let from = self.tab;
                let new = self.new_tab(buf);
                if let Some(w) = self.wins.get_mut(&new) {
                    (w.cur, w.top) = (cur, top);
                }
                self.tabs[from].root.remove(me);
                self.tabs[from].focus = self.tabs[from].windows()[0];
                self.wins.remove(&me);
                self.layout();
            }
            _ => {}
        }
    }

    fn swap(&mut self, a: WinId, b: WinId) {
        fn walk(n: &mut Node, a: WinId, b: WinId) {
            match n {
                Node::Leaf(w) if *w == a => *w = b,
                Node::Leaf(w) if *w == b => *w = a,
                Node::Leaf(_) => {}
                Node::Split { parts, .. } => parts.iter_mut().for_each(|p| walk(&mut p.0, a, b)),
            }
        }
        walk(&mut self.tabs[self.tab].root, a, b);
        self.layout();
    }

    pub fn window_even(&mut self) {
        self.tabs[self.tab].root.even();
        self.layout();
    }

    pub fn window_grow(&mut self, across: bool, by: i32) {
        let me = self.win_id();
        if across && let Some(f) = &mut self.win_mut().fixed {
            *f = f.saturating_add_signed(by as isize).max(10);
        } else {
            let whole = if across { self.size.0 } else { self.size.1 };
            self.tabs[self.tab].root.grow(me, across, by as f32 / whole.max(1) as f32);
        }
        self.layout();
    }

    /// Moves the line right of a window or below it.
    pub fn move_border(&mut self, id: WinId, across: bool, by: i32) {
        if let Some(f) = self.wins.get_mut(&id).and_then(|w| w.fixed.as_mut()).filter(|_| across) {
            *f = f.saturating_add_signed(by as isize).max(10);
        } else {
            let wins = &self.wins;
            let ends = |w: WinId| {
                let r = wins[&w].rect;
                if across { (r.x, r.right()) } else { (r.y, r.bottom()) }
            };
            self.tabs[self.tab].root.shift(id, across, by as f32, &ends);
        }
        self.layout();
        self.dirty = true;
    }

    /// Leaves the panels: goes to the last window that holds text.
    pub fn focus_file_window(&mut self) {
        let text = |ed: &Editor, w: WinId| ed.wins[&w].fixed.is_none() && ed.wins[&w].side.is_none();
        let me = self.win_id();
        if text(self, me) {
            return;
        }
        if self.diff().is_some() {
            self.leave_diff();
            return self.focus_file_window();
        }
        let t = &self.tabs[self.tab];
        let prev = t.prev;
        let hit = Some(prev)
            .filter(|w| t.windows().contains(w) && text(self, *w))
            .or_else(|| t.windows().into_iter().find(|w| text(self, *w)));
        match hit {
            Some(w) => self.focus(w),
            None => {
                let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                let w = self.add_window(b);
                self.tabs[self.tab].root.insert(me, Node::Leaf(w), true, false);
                self.layout();
                self.focus(w);
            }
        }
    }

    // ---- what a window shows

    pub fn text_width(&self, w: &Window) -> usize {
        w.rect.w.saturating_sub(gutter(&self.bufs[&w.buf])).max(1)
    }

    /// The screen rows of a line, with the old lines of an inline diff above it.
    pub fn rows_of(&self, w: &Window, line: usize) -> usize {
        let b = &self.bufs[&w.buf];
        let extra = w.inline.as_ref().filter(|h| h.new.start == line).map_or(0, |h| h.old.len());
        if !w.wrap {
            return 1 + extra;
        }
        let s = b.text.line(line);
        let tw = self.text_width(w);
        if s.len() <= tw && !s.contains('\t') {
            return 1 + extra;
        }
        to_vis(s, s.len(), b.width_of_tab()).max(1).div_ceil(tw) + extra
    }

    /// Moves the window's top so the cursor stays away from the edges.
    pub fn scroll_to_cursor(&mut self) {
        let id = self.win_id();
        if self.wins[&id].side.is_some() {
            self.scroll_diff();
            return;
        }
        let w = &self.wins[&id];
        let b = &self.bufs[&w.buf];
        let h = w.rect.h;
        let off = if b.role == Role::File || b.role == Role::Scratch { self.settings.scroll_off } else { 2 };
        let so = off.min(h.saturating_sub(1) / 2);
        let line = w.cur.line.min(b.text.last());
        let mut top = w.top.min(b.text.last());
        // The highest line that still leaves `so` rows above the cursor.
        let mut high = line;
        let mut rows = 0;
        while high > 0 && rows < so {
            high -= 1;
            rows += self.rows_of(w, high);
        }
        top = top.min(high);
        // The lowest line that keeps the cursor and `so` rows below it in the window.
        let mut need = self.rows_of(w, line);
        let mut l = line;
        let mut below = 0;
        while l < b.text.last() && below < so {
            l += 1;
            let r = self.rows_of(w, l);
            below += r;
            need += r;
        }
        let mut low = line;
        while low > 0 {
            let r = self.rows_of(w, low - 1);
            if need + r > h {
                break;
            }
            need += r;
            low -= 1;
        }
        top = top.max(low.min(line));
        let vis = to_vis(b.text.line(line), w.cur.col, b.width_of_tab());
        let tw = self.text_width(w);
        let mut left = w.left;
        if w.wrap {
            left = 0;
        } else if vis < left {
            left = vis.saturating_sub(tw / 2);
        } else if vis >= left + tw {
            left = vis + 1 - tw / 2;
        }
        let w = self.win_mut();
        (w.top, w.left) = (top, left);
    }

    pub fn center(&mut self) {
        self.put_line('z');
    }

    /// Puts the cursor line at the top, the middle or the bottom of the window.
    pub fn put_line(&mut self, place: char) {
        let w = self.win();
        if w.side.is_some() {
            self.put_diff_line(place);
            return;
        }
        let h = w.rect.h;
        let own = self.rows_of(w, w.cur.line);
        let above = match place {
            't' => 0,
            'b' => h.saturating_sub(own),
            _ => h.saturating_sub(own) / 2,
        };
        let mut top = w.cur.line;
        let mut rows = 0;
        while top > 0 {
            rows += self.rows_of(w, top - 1);
            if rows > above {
                break;
            }
            top -= 1;
        }
        self.win_mut().top = top;
    }

    /// Scrolls the text and takes the cursor along when it would leave the window.
    pub fn scroll_by(&mut self, id: WinId, by: isize) {
        if self.wins[&id].side.is_some() {
            self.scroll_diff_by(id, by);
            return;
        }
        let w = &self.wins[&id];
        let last = self.bufs[&w.buf].text.last();
        let top = w.top.saturating_add_signed(by).min(last);
        let so = self.settings.scroll_off.min(w.rect.h.saturating_sub(1) / 2);
        let (bottom, _) = self.last_line(w, top);
        let low = if top == 0 { 0 } else { top + so };
        let high = if bottom >= last { last } else { bottom.saturating_sub(so) };
        let line = w.cur.line.clamp(low.min(high), high.max(low.min(high)));
        let moved = line != w.cur.line;
        if let Some(w) = self.wins.get_mut(&id) {
            w.top = top;
        }
        if moved {
            self.go_line(id, line);
        }
    }

    /// The last line that shows when the window starts at `top`, and the rows it leaves free.
    pub fn last_line(&self, w: &Window, top: usize) -> (usize, usize) {
        let last = self.bufs[&w.buf].text.last();
        let mut free = w.rect.h;
        let mut l = top;
        loop {
            let r = self.rows_of(w, l);
            if r > free {
                return (l.saturating_sub(1).max(top), free);
            }
            free -= r;
            if l == last {
                return (l, free);
            }
            l += 1;
        }
    }

    /// Goes to a line and keeps the column.
    pub fn go_line(&mut self, id: WinId, line: usize) {
        let w = &self.wins[&id];
        let b = &self.bufs[&w.buf];
        let s = b.text.line(line);
        let past = !matches!(self.mode, crate::editor::Mode::Normal);
        let col = if w.want == usize::MAX {
            if past { s.len() } else { last_col(s) }
        } else {
            let c = from_vis(s, w.want, b.width_of_tab());
            if past { c } else { c.min(last_col(s)) }
        };
        if let Some(w) = self.wins.get_mut(&id) {
            w.cur = pos(line, col);
        }
    }

    /// The text under a cell of the screen.
    pub fn at_cell(&self, id: WinId, x: usize, y: usize) -> Pos {
        let w = &self.wins[&id];
        let b = &self.bufs[&w.buf];
        if w.side.is_some() {
            return self.at_diff_cell(id, x, y);
        }
        let mut row = y.saturating_sub(w.rect.y);
        let mut line = w.top;
        while line < b.text.last() {
            let r = self.rows_of(w, line);
            if row < r {
                break;
            }
            row -= r;
            line += 1;
        }
        let x = x.saturating_sub(w.rect.x + gutter(b));
        let vis = if w.wrap { row * self.text_width(w) + x } else { w.left + x };
        pos(line, from_vis(b.text.line(line), vis, b.width_of_tab()))
    }

    // ---- jumps

    /// Remembers the cursor before a far jump.
    pub fn push_jump(&mut self) {
        let here = (self.buf_id(), self.cur());
        self.buf_mut().marks.insert('\'', here.1);
        let w = self.win_mut();
        w.jumps.retain(|j| !(j.0 == here.0 && j.1.line == here.1.line));
        w.jumps.push(here);
        if w.jumps.len() > 100 {
            w.jumps.remove(0);
        }
        w.jump_at = w.jumps.len();
    }

    pub fn jump(&mut self, back: bool, count: usize) {
        for _ in 0..count {
            let here = (self.buf_id(), self.cur());
            let w = self.win_mut();
            if back {
                if w.jump_at == w.jumps.len() {
                    // Keeps the place to come back to.
                    w.jumps.retain(|j| !(j.0 == here.0 && j.1.line == here.1.line));
                    w.jumps.push(here);
                    w.jump_at = w.jumps.len() - 1;
                }
                if w.jump_at == 0 {
                    return;
                }
                w.jump_at -= 1;
            } else {
                if w.jump_at + 1 >= w.jumps.len() {
                    return;
                }
                w.jump_at += 1;
            }
            let (b, p) = w.jumps[w.jump_at];
            self.go(b, p);
        }
    }

    /// Shows a buffer at a place, in the middle of the window when it is far away.
    pub fn go(&mut self, buf: BufId, p: Pos) {
        if !self.bufs.contains_key(&buf) {
            return;
        }
        let same = self.buf_id() == buf;
        if !same {
            self.show(buf);
        }
        let p = self.buf().text.clamp(p);
        self.set_cur(p);
        let w = self.win();
        let (bottom, _) = self.last_line(w, w.top);
        if !same || p.line < w.top || p.line > bottom {
            self.center();
        }
    }
}
