//! Draws the text of a window: colours, signs, line numbers and marks.

use std::ops::Range;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;

use crate::buffer::Buffer;
use crate::color::{BOLD, STRIKE, Style, Theme, UNDERCURL};
use crate::diffview::Row;
use crate::editor::{Editor, Mode};
use crate::git;
use crate::grid::{Grid, Rect, Shape, fit, text_width, width};
use crate::syntax;
use crate::text::{Pos, char_at, from_vis, next_col, pos, to_vis};
use crate::window::{BLAME, WinId, Window, gutter};

pub type Span = (Range<usize>, Style);

/// One line of text and what goes over it.
#[derive(Default)]
pub struct Line<'a> {
    pub text: &'a str,
    pub base: Style,
    /// Later spans go over earlier ones.
    pub spans: Vec<Span>,
    /// Text of a language server inside the line.
    pub hints: Vec<(usize, &'a str)>,
    /// Text after the end of the line.
    pub tail: Option<(String, Style)>,
    /// The cell after the end, for a selected line break.
    pub eol: Option<Style>,
    pub cursor: Option<usize>,
    pub tab: usize,
    pub wrap: bool,
    pub left: usize,
    /// Shows tabs, spaces at the end and hard spaces.
    pub list: bool,
}

struct Pen<'a> {
    g: &'a mut Grid,
    r: Rect,
    x: usize,
    row: usize,
    wrap: bool,
    base: Style,
}

impl Pen<'_> {
    fn start_row(&mut self) {
        let r = Rect::new(self.r.x, self.r.y + self.row, self.r.w, 1);
        self.g.fill(r, self.base);
    }

    /// Makes room for a character. False when the window is full.
    fn room(&mut self, w: usize) -> bool {
        if self.x + w <= self.r.w {
            return true;
        }
        if !self.wrap || self.row + 1 >= self.r.h {
            return false;
        }
        self.row += 1;
        self.x = 0;
        self.start_row();
        w <= self.r.w
    }

    fn put(&mut self, s: &str, st: Style) -> bool {
        let w = width(s);
        if !self.room(w) {
            return false;
        }
        self.g.put_one(self.r.x + self.x, self.r.y + self.row, s, st);
        self.x += w;
        true
    }
}

/// Draws a line and gives the rows it took and the cell of the cursor.
pub fn put_line(g: &mut Grid, r: Rect, l: &Line, th: &Theme) -> (usize, Option<(usize, usize)>) {
    if r.w == 0 || r.h == 0 {
        return (1, None);
    }
    let quiet = Style::fg(th.muted);
    let first = if l.wrap { 0 } else { from_vis(l.text, l.left, l.tab) };
    let mut vis = if first == 0 { 0 } else { to_vis(l.text, first, l.tab) };
    let end = from_vis(&l.text[first..], r.w * r.h, l.tab) + first;
    let mut styles = vec![l.base; end - first + 1];
    for (s, st) in &l.spans {
        let (a, b) = (s.start.clamp(first, end), s.end.clamp(first, end));
        for x in &mut styles[a - first..b - first] {
            *x = x.under(*st);
        }
    }
    let trail = if l.list { l.text.trim_end_matches(' ').len() } else { l.text.len() };
    let mut p = Pen { g, r, x: 0, row: 0, wrap: l.wrap, base: l.base };
    p.start_row();
    let mut hit = None;
    let mut hints = l.hints.iter().peekable();
    let mut full = false;
    for (i, c) in l.text[first..end].grapheme_indices(true) {
        let at = first + i;
        while let Some((_, s)) = hints.next_if(|h| h.0 <= at) {
            let st = Style::fg(th.muted).on(th.blend(th.muted, 10));
            s.graphemes(true).all(|c| p.put(c, l.base.under(st)));
        }
        let st = styles[at - first];
        let w = if c == "\t" { l.tab - vis % l.tab } else { width(c) };
        // A tab or a wide character can start left of the window.
        let cut = if l.wrap { 0 } else { l.left.saturating_sub(vis) };
        vis += w;
        if cut > 0 {
            if l.cursor == Some(at) {
                hit = Some((r.x, r.y));
            }
            (cut..w).all(|_| p.put(" ", st));
            continue;
        }
        if !p.room(if c == "\t" { 1 } else { w }) {
            full = true;
            break;
        }
        if l.cursor == Some(at) {
            hit = Some((r.x + p.x, r.y + p.row));
        }
        if c == "\t" {
            for k in 0..w {
                let mark = l.list && k == 0;
                if !p.put(if mark { "»" } else { " " }, if mark { st.under(quiet) } else { st }) {
                    break;
                }
            }
        } else if l.list && c == " " && at >= trail {
            p.put("·", st.under(quiet));
        } else if l.list && c == "\u{a0}" {
            p.put("␣", st.under(quiet));
        } else {
            p.put(c, st);
        }
    }
    if !full {
        for (_, s) in hints {
            let st = Style::fg(th.muted).on(th.blend(th.muted, 10));
            s.graphemes(true).all(|c| p.put(c, l.base.under(st)));
        }
        if l.cursor.is_some_and(|c| c >= l.text.len()) && hit.is_none() && end == l.text.len() {
            hit = Some((r.x + p.x.min(r.w - 1), r.y + p.row));
        }
        if let Some(st) = l.eol
            && p.x < r.w
        {
            p.put(" ", l.base.under(st));
        }
        if let Some((s, st)) = &l.tail {
            let free = r.w.saturating_sub(p.x);
            for c in fit(s, free).graphemes(true) {
                p.put(c, l.base.under(*st));
            }
        }
    }
    (p.row + 1, hit)
}

/// A styled range over several lines. The flag also paints the line break.
type Mark = (Pos, Pos, Style, bool);

/// The parts of the marks that touch a line.
fn on_line(marks: &[Mark], n: usize, len: usize, out: &mut Vec<Span>) -> Option<Style> {
    let mut eol = None;
    for (a, b, st, breaks) in marks.iter().filter(|m| m.0.line <= n && n <= m.1.line) {
        let from = if a.line == n { a.col } else { 0 };
        let to = if b.line == n { b.col } else { len };
        if from < to {
            out.push((from..to, *st));
        }
        if *breaks && b.line > n {
            eol = Some(*st);
        }
    }
    eol
}

pub fn severity(th: &Theme, s: u8) -> (char, crate::color::Rgb) {
    match s {
        1 => ('E', th.love),
        2 => ('W', th.gold),
        3 => ('I', th.foam),
        _ => ('H', th.iris),
    }
}

/// The sign of a line with a diagnostic.
pub const DOT: char = '●';

/// The git sign of a line.
fn git_sign(b: &Buffer, n: usize, th: &Theme) -> Option<(char, crate::color::Rgb)> {
    let h = b
        .hunks
        .iter()
        .find(|h| if h.new.is_empty() { h.new.start.saturating_sub(1) == n } else { h.new.contains(&n) })?;
    Some(if h.new.is_empty() {
        (if h.new.start == 0 { '▔' } else { '▁' }, th.love)
    } else if n - h.new.start < h.old.len() {
        ('▎', th.rose)
    } else {
        ('▎', th.foam)
    })
}

/// A window as cells.
pub struct Pane {
    pub grid: Grid,
    /// The rows above the top of the window. They show while the text scrolls.
    pub lead: usize,
    pub cursor: Option<(usize, usize)>,
    /// The first row of the cursor line and how many it has.
    pub line: Option<(usize, usize)>,
}

type Cells = Option<(usize, usize)>;

impl Editor {
    /// Draws a window with some rows more than fit in it.
    pub fn pane(&mut self, id: WinId, above: usize, below: usize) -> Pane {
        let w = &self.wins[&id];
        let (rect, top, side) = (w.rect, w.top, w.side.is_some() && self.diff().is_some());
        let (above, below) = if self.terminal_live(id) { (0, 0) } else { (above, below) };
        let mut lead = 0;
        let mut from = top;
        if side {
            let d = self.tabs[self.tab].diff.as_mut().expect("the side of a diff has a diff");
            lead = above.min(d.top);
            d.top -= lead;
        } else {
            while lead < above && from > 0 {
                from -= 1;
                lead += self.rows_of(w, from);
            }
        }
        let h = rect.h + lead + below;
        let set = |ed: &mut Editor, rect: Rect, top: usize| {
            if let Some(w) = ed.wins.get_mut(&id) {
                (w.rect, w.top) = (rect, top);
            }
        };
        set(self, Rect::new(0, 0, rect.w, h), from);
        let mut grid = Grid::new(rect.w, h);
        let (cursor, line) = self.draw_window(&mut grid, id);
        set(self, rect, top);
        if let Some(d) = self.tabs[self.tab].diff.as_mut().filter(|_| side) {
            d.top += lead;
        }
        let cursor = cursor.filter(|(x, y)| *x < grid.w && *y < grid.h);
        Pane { grid, lead, cursor, line }
    }

    pub fn cursor_shape(&self) -> Shape {
        match self.mode {
            Mode::Insert => Shape::Bar,
            Mode::Replace => Shape::Underline,
            Mode::Terminal => self.terms.get(&self.buf_id()).map_or(Shape::Block, |t| t.cursor_shape()),
            // Only after a pause, else it flashes at the old place when the keys come fast.
            _ if !self.pending.is_empty()
                && self.operator_waits()
                && self.pending_since.elapsed().as_millis() as u64 >= crate::ui::KEY_HELP_MS =>
            {
                Shape::Underline
            }
            _ => Shape::Block,
        }
    }

    /// The first and the last place of the selection, for a window of the focused buffer.
    fn selection(&self, b: &Buffer, lines: &Range<usize>) -> Vec<Mark> {
        let Mode::Visual(kind) = self.mode else { return vec![] };
        let st = Style::default().on(self.theme.blend(self.theme.iris, 35));
        let (a, z) = (self.anchor.min(self.cur()), self.anchor.max(self.cur()));
        let after = |p: Pos| pos(p.line, next_col(b.text.line(p.line), p.col));
        match kind {
            'v' => {
                let end = after(z);
                // The cursor can stand on the line break.
                if z.col >= b.text.line(z.line).len() && z.line < b.text.last() {
                    return vec![(a, pos(z.line + 1, 0), st, true)];
                }
                vec![(a, end, st, true)]
            }
            'V' => vec![(pos(a.line, 0), pos(z.line + 1, 0), st, true)],
            _ => {
                let tab = b.width_of_tab();
                let col = |p: Pos| to_vis(b.text.line(p.line), p.col, tab);
                let end = |p: Pos| col(after(p)).max(col(p) + 1);
                let from = col(a).min(col(z));
                let to = if self.block_end { usize::MAX } else { end(a).max(end(z)) };
                (a.line.max(lines.start)..=z.line.min(lines.end))
                    .map(|l| {
                        let s = b.text.line(l);
                        let x = if to == usize::MAX { s.len() } else { from_vis(s, to, tab) };
                        (pos(l, from_vis(s, from, tab)), pos(l, x), st, false)
                    })
                    .collect()
            }
        }
    }

    /// Everything that goes over the syntax colours, lowest first.
    fn marks(&self, w: &Window, b: &Buffer, lines: Range<usize>) -> Vec<Mark> {
        let th = &self.theme;
        let mut v: Vec<Mark> = Vec::new();
        let me = w.id == self.win_id();
        let seen = |a: Pos, b: Pos| a.line < lines.end && b.line >= lines.start;
        for d in b.diagnostics().filter(|d| seen(d.start, d.end)) {
            let tagged = |n: u64| d.raw["tags"].as_array().is_some_and(|t| t.iter().any(|t| t.as_u64() == Some(n)));
            if tagged(1) {
                v.push((d.start, d.end, Style::fg(th.subtle), false));
            }
            if tagged(2) {
                v.push((d.start, d.end, Style::default().with(STRIKE), false));
            }
        }
        let bg = |c| Style::default().on(c);
        v.extend(self.lsp.marks.iter().filter(|m| m.0 == b.id).map(|m| (m.1, m.2, bg(th.hl_med), false)));
        let preview = self.cmdline.as_ref().and_then(|c| c.preview.as_ref()).filter(|p| p.buf == b.id);
        let pat = self.search.as_ref().filter(|_| self.highlight && preview.is_none());
        let strong = Style::fg(th.base).on(th.gold);
        if let Some(p) = pat {
            let hits = p.all(&b.text, lines.start, lines.end);
            for (x, y) in hits {
                let here = me && x <= w.cur && w.cur < y;
                v.push((x, y, if here { strong } else { bg(th.blend(th.gold, 20)) }, false));
            }
        }
        for sev in [4, 3, 2, 1] {
            for d in b.diagnostics().filter(|d| d.severity == sev && seen(d.start, d.end)) {
                let mut end = d.end;
                if d.start == d.end {
                    let s = b.text.line(d.start.line);
                    end.col = next_col(s, d.start.col);
                    if d.start.col >= s.len() {
                        v.push((pos(d.start.line, crate::text::last_col(s)), end, under(severity(th, sev).1), false));
                        continue;
                    }
                }
                v.push((d.start, end, under(severity(th, sev).1), false));
            }
        }
        if let Some(s) = self.snippet.as_ref().filter(|s| s.buf == b.id)
            && let Some(stops) = s.stops.get(s.at)
        {
            v.extend(stops.iter().map(|(x, y)| (*x, *y, bg(th.blend(th.iris, 15)), false)));
        }
        if me {
            v.extend(self.selection(b, &lines));
            let s = b.text.line(w.cur.line);
            let at = match self.mode {
                Mode::Insert if w.cur.col > 0 => crate::text::prev_col(s, w.cur.col),
                _ => w.cur.col,
            };
            if "()[]{}".contains(char_at(s, at))
                && b.is_file()
                && let Some(p) = crate::motion::matching(&b.text, pos(w.cur.line, at))
            {
                let st = Style::fg(th.pine).on(th.blend(th.pine, 25));
                v.extend([pos(w.cur.line, at), p].map(|p| (p, pos(p.line, p.col + 1), st, false)));
            }
            if let Some(m) = self.confirm.as_ref().and_then(|c| c.mark) {
                v.push((m.0, m.1, strong, false));
            }
        }
        if let Some((id, places, _)) = &self.flash
            && *id == b.id
        {
            v.extend(places.iter().map(|(x, y)| (*x, *y, strong, false)));
        }
        v
    }

    /// Signs and the line number.
    fn draw_gutter(&self, g: &mut Grid, x: usize, y: usize, w: &Window, b: &Buffer, n: usize) {
        let th = &self.theme;
        if gutter(b) < 2 {
            return;
        }
        let mut x = x;
        if let Some((v, blame)) = &b.blame {
            let st = Style::fg(if *v == b.version { th.subtle } else { th.muted });
            let first = n == w.top
                || blame.get(n).map(|b| &b.hash) != n.checked_sub(1).and_then(|n| blame.get(n)).map(|b| &b.hash);
            if let Some(c) = blame.get(n).filter(|_| first) {
                let when = if c.committed() { git::ago(c.time) } else { "not committed".into() };
                let name = fit(&c.author, BLAME - text_width(&when) - 3);
                g.put(x, y, &name, st, x + BLAME - 1);
                g.put(x + BLAME - 1 - text_width(&when), y, &when, Style::fg(th.muted), x + BLAME - 1);
            }
            x += BLAME;
        }
        let worst = b.diagnostics().filter(|d| d.start.line == n).map(|d| d.severity).min();
        let sign = match worst {
            Some(s) => Some((DOT, severity(th, s).1)),
            None if w.side.is_none() => git_sign(b, n, th),
            None => None,
        };
        if let Some((c, col)) = sign {
            g.set(x, y, c, Style::fg(col));
        }
        let digits = b.text.len().to_string().len().max(3);
        let (s, st) = if n == w.cur.line {
            let s = if self.settings.relative_numbers {
                format!("{:<digits$}", n + 1)
            } else {
                format!("{:>digits$}", n + 1)
            };
            (s, Style::fg(th.text).with(BOLD))
        } else {
            let k = if self.settings.relative_numbers { n.abs_diff(w.cur.line) } else { n + 1 };
            (format!("{k:>digits$}"), Style::fg(th.muted))
        };
        g.put(x + 2, y, &s, st, x + 2 + digits);
    }

    fn syntax_rows(&mut self, id: usize, lines: Range<usize>) -> Option<Arc<Vec<syntax::Row>>> {
        let b = self.bufs.get_mut(&id)?;
        let s = b.syntax.as_mut()?;
        Some(s.rows(&b.text, b.version, lines))
    }

    fn colours(&self, rows: Option<&syntax::Row>) -> Vec<Span> {
        let caps = rows.into_iter().flatten();
        caps.filter_map(|(r, name)| Some((r.clone(), self.theme.capture(name)?))).collect()
    }

    fn draw_window(&mut self, g: &mut Grid, id: WinId) -> (Cells, Cells) {
        if self.wins[&id].side.is_some() && self.diff().is_some() {
            return self.draw_side(g, id);
        }
        if self.terminal_live(id) {
            return (self.draw_terminal(g, id), None);
        }
        let w = &self.wins[&id];
        let lines = w.top..(w.top + w.rect.h).min(self.bufs[&w.buf].text.len());
        let syn = self.syntax_rows(w.buf, lines.clone());
        let th = self.theme;
        let w = &self.wins[&id];
        let b = &self.bufs[&w.buf];
        let marks = self.marks(w, b, lines.clone());
        let me = id == self.win_id();
        let text = Rect::new(w.rect.x + gutter(b), w.rect.y, self.text_width(w), w.rect.h);
        let hints = self.lsp.hints.get(&b.id).filter(|h| h.0 == b.version && self.settings.inlay_hints);
        let preview = self.cmdline.as_ref().and_then(|c| c.preview.as_ref()).filter(|p| p.buf == b.id);
        let visual = me && matches!(self.mode, Mode::Visual(_));
        let conflicts = b.conflicts();
        let said = b.path.as_deref().filter(|_| b.is_file()).map(|p| self.comments_on(b.id, p)).unwrap_or_default();
        let mut y = 0;
        let (mut cursor, mut line) = (None, None);
        for n in lines.clone() {
            if let Some(h) = w.inline.as_ref().filter(|h| h.new.start == n) {
                y += self.old_lines(g, text, y, b, h);
            }
            if y >= text.h {
                break;
            }
            let s = b.text.line(n);
            let mut l = Line {
                text: s,
                tab: b.width_of_tab(),
                wrap: w.wrap,
                left: w.left,
                list: b.is_file(),
                spans: self.colours(syn.as_ref().and_then(|r| r.get(n - lines.start))),
                ..Line::default()
            };
            l.base = self.page();
            if let Some(c) = conflicts.iter().find(|c| (c.start..=c.end).contains(&n)) {
                let part = "otb".chars().find(|s| c.side(*s).is_some_and(|r| r.contains(&n)));
                l.base = l.base.on(match part {
                    Some('o') => th.blend(th.foam, 15),
                    Some('t') => th.blend(th.iris, 15),
                    Some(_) => th.blend(th.gold, 10),
                    None => th.overlay,
                });
                if part.is_none() {
                    l.spans.push((0..s.len(), Style::fg(th.subtle).with(BOLD)));
                }
            }
            if w.inline.as_ref().is_some_and(|h| h.new.contains(&n)) {
                l.base = l.base.on(th.blend(th.foam, 20));
            }
            if let Some(v) = b.spans.get(n) {
                l.spans.extend(v.iter().cloned());
            }
            l.eol = on_line(&marks, n, s.len(), &mut l.spans);
            if let Some((_, h)) = hints {
                l.hints = h.iter().filter(|h| h.0.line == n).map(|h| (h.0.col, h.1.as_str())).collect();
            }
            let mut other = None;
            if let Some(p) = preview.filter(|p| (p.lines.0..=p.lines.1).contains(&n)) {
                let hot = Style::fg(th.base).on(th.rose);
                match &p.with {
                    Some(with) => {
                        other = p
                            .pat
                            .replace(s, with, p.all)
                            .map(|(s, v)| (s, v.into_iter().map(|(a, b)| (a..b, hot)).collect()))
                    }
                    None => l.spans.extend(p.pat.in_line(s).into_iter().map(|(a, b)| (a..b, hot))),
                }
            }
            let new;
            if let Some((s, spans)) = other {
                new = s;
                (l.text, l.spans) = (&new, spans);
            }
            if me && n == w.cur.line {
                l.cursor = Some(w.cur.col);
                l.tail = self.tail(b, n);
            }
            if let Some((_, c)) = said.iter().find(|c| c.0 == n) {
                l.tail = Some((format!("  \u{f075} {}", c.text), Style::fg(th.iris)));
            }
            self.draw_gutter(g, w.rect.x, text.y + y, w, b, n);
            let area = Rect::new(text.x, text.y + y, text.w, text.h - y);
            let (rows, hit) = put_line(g, area, &l, &th);
            if let Some(bg) = l.base.bg {
                g.tint(Rect::new(w.rect.x, area.y, gutter(b), rows), bg);
            }
            if n == w.cur.line && !visual {
                line = Some((area.y, rows));
            }
            cursor = cursor.or(hit);
            y += rows;
        }
        (cursor.filter(|_| me), line)
    }

    /// The text after the cursor line: who changed it.
    fn tail(&self, b: &Buffer, n: usize) -> Option<(String, Style)> {
        let ((id, line, version), s) = self.blame.as_ref()?;
        let here = (*id, *line, *version) == (b.id, n, b.version) && self.settings.blame && self.mode == Mode::Normal;
        here.then(|| (format!("  {s}"), Style::fg(self.theme.muted)))
    }

    /// The lines of the git index above a changed line.
    fn old_lines(&self, g: &mut Grid, r: Rect, y: usize, b: &Buffer, h: &git::Hunk) -> usize {
        let Some(base) = &b.base else { return 0 };
        let st = self.page().on(self.theme.blend(self.theme.love, 20));
        for (i, n) in h.old.clone().enumerate().take(r.h.saturating_sub(y)) {
            let Some(s) = base.get(n) else { break };
            let l = Line { text: s, base: st, tab: b.width_of_tab(), ..Line::default() };
            put_line(g, Rect::new(r.x, r.y + y + i, r.w, 1), &l, &self.theme);
        }
        h.old.len()
    }

    /// One side of a diff.
    fn draw_side(&mut self, g: &mut Grid, id: WinId) -> (Cells, Cells) {
        let w = &self.wins[&id];
        let (Some(side), buf, h, Some(d)) = (w.side, w.buf, w.rect.h, self.diff()) else { return (None, None) };
        let shown = d.top..(d.top + h).min(d.rows.len());
        let nums = |i: usize| d.rows[i].line(side).filter(|_| !matches!(d.rows[i], Row::Fold { .. }));
        let (a, z) = (shown.clone().find_map(nums).unwrap_or(0), shown.clone().rev().find_map(nums).unwrap_or(0));
        let lines = a..z + 1;
        let syn = self.syntax_rows(buf, lines.clone());
        let th = self.theme;
        let w = &self.wins[&id];
        let b = &self.bufs[&buf];
        let Some(d) = self.diff() else { return (None, None) };
        let other = &self.bufs[&self.wins[&d.wins[1 - side]].buf];
        let marks = self.marks(w, b, lines);
        let me = id == self.win_id();
        let r = w.rect;
        let text = Rect::new(r.x + gutter(b), r.y, self.text_width(w), r.h);
        let visual = me && matches!(self.mode, Mode::Visual(_));
        // A deleted file has no new side, so its notes go to the old one.
        let empty = |b: &Buffer| b.text.len() == 1 && b.text.line(0).is_empty();
        let notes = if empty(&self.bufs[&self.wins[&d.wins[1]].buf]) { 0 } else { 1 };
        let (mut cursor, mut line) = (None, None);
        for (y, i) in (r.y..).zip(shown) {
            let area = Rect::new(text.x, y, text.w, 1);
            match &d.rows[i] {
                Row::Note { hunk, line: row } => {
                    if side == notes {
                        let bg = th.blend(th.gold, 10);
                        g.fill(Rect::new(r.x, y, r.w, 1), Style::default().on(bg));
                        let rows = d.notes.get(hunk).map(|n| crate::diffview::note_rows(n, r.w)).unwrap_or_default();
                        if let Some(s) = rows.get(*row) {
                            g.put(text.x, y, s, Style::fg(th.gold).on(bg), r.right());
                        }
                    }
                }
                Row::Comment(n) => {
                    if side == notes {
                        let bg = th.blend(th.iris, 20);
                        g.fill(Rect::new(r.x, y, r.w, 1), Style::default().on(bg));
                        g.put(text.x, y, &d.comments[*n], Style::fg(th.text).on(bg), r.right());
                    }
                }
                Row::Fold { old, new } => {
                    let n = if side == 0 { old } else { new };
                    let on = n.contains(&w.cur.line) && !visual;
                    let st = Style::fg(if on { th.text } else { th.muted }).on(th.blend(th.overlay, 55));
                    g.fill(Rect::new(r.x, y, r.w, 1), st);
                    g.put(text.x, y, &format!("{} lines without changes", n.len()), st, text.right());
                    if on {
                        line = Some((y, 1));
                        cursor = me.then_some((text.x, y));
                    }
                }
                row @ Row::Line { old, new, changed } => {
                    let Some(n) = row.line(side) else {
                        g.fill(Rect::new(r.x, y, r.w, 1), Style::default().on(th.blend(th.overlay, 40)));
                        continue;
                    };
                    let s = b.text.line(n);
                    let mut l = Line {
                        text: s,
                        base: self.page(),
                        tab: b.width_of_tab(),
                        left: w.left,
                        list: b.is_file(),
                        spans: self.colours(syn.as_ref().and_then(|v| v.get(n - a))),
                        ..Line::default()
                    };
                    let pair = if side == 0 { new } else { old };
                    if *changed {
                        let tint = if side == 0 { th.love } else { th.foam };
                        l.base = l.base.on(th.blend(tint, 13));
                        if let Some(p) = pair {
                            let (part, _) = git::inner(s, other.text.line(*p));
                            l.spans.push((part, Style::default().on(th.blend(tint, 32))));
                        }
                    }
                    if n == w.cur.line {
                        if !visual {
                            line = Some((y, 1));
                        }
                        l.cursor = me.then_some(w.cur.col);
                    }
                    l.eol = on_line(&marks, n, s.len(), &mut l.spans);
                    self.draw_gutter(g, r.x, y, w, b, n);
                    if let Some(bg) = l.base.bg {
                        g.tint(Rect::new(r.x, y, gutter(b), 1), bg);
                    }
                    cursor = cursor.or(put_line(g, area, &l, &th).1);
                }
            }
        }
        (cursor.filter(|_| me), line)
    }

    /// Text without a background of its own.
    pub fn page(&self) -> Style {
        Style::fg(self.theme.text)
    }
}

fn under(c: crate::color::Rgb) -> Style {
    Style { sp: Some(c), attrs: UNDERCURL, ..Style::default() }
}
