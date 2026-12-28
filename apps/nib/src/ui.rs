//! Draws the whole screen: windows, the status line, the command line and the boxes over the text.

use std::collections::HashSet;

use unicode_segmentation::UnicodeSegmentation;

use crate::buffer::Role;
use crate::color::{BOLD, Rgb, Style, UNDERLINE};
use crate::editor::{Editor, Float, Level, Mode};
use crate::grid::{Grid, Rect, Shape, fit, fit_end, text_width, width};
use crate::icons::file_icon;
use crate::key::{Key, parse_keys, show_keys};
use crate::keymap::{self, GROUPS, KEYS, Parsed};
use crate::paint::{Line, Span, put_line, severity};
use crate::syntax::{self, Syntax};
use crate::text::{Pos, Text, to_vis};

pub const KEY_HELP_MS: u64 = 200;

type Cursor = Option<(usize, usize, Shape)>;
/// A line of a box, with colours.
type Rich = (String, Vec<Span>);

impl Editor {
    pub fn draw(&mut self) -> (Grid, Cursor) {
        let (w, h) = self.size;
        let mut g = Grid::new(w, h);
        if w < 10 || h < 4 {
            return (g, None);
        }
        g.fill(Rect::new(0, 0, w, h), self.page());
        self.draw_tabs(&mut g);
        let mut at = None;
        let wins = self.tabs[self.tab].windows();
        for id in &wins {
            at = self.draw_window(&mut g, *id).or(at);
        }
        self.draw_borders(&mut g);
        self.draw_status(&mut g);
        self.draw_notes(&mut g);
        let shape = match self.mode {
            Mode::Insert => Shape::Bar,
            Mode::Replace => Shape::Underline,
            Mode::Terminal => self.terms.get(&self.buf_id()).map_or(Shape::Block, |t| t.cursor_shape()),
            _ if !self.pending.is_empty() => Shape::Underline,
            _ => Shape::Block,
        };
        let mut cursor = at.map(|(x, y)| (x, y, shape));
        if let Some((x, y)) = at {
            self.draw_completion(&mut g, y);
            self.draw_float(&mut g, x, y);
        }
        if self.picker.is_some() {
            cursor = self.draw_picker(&mut g);
        } else if let Some(c) = self.draw_bottom(&mut g) {
            cursor = Some(c);
        }
        self.draw_key_help(&mut g);
        (g, cursor)
    }

    /// The background of boxes over the text.
    fn box_style(&self) -> Style {
        Style::fg(self.theme.text).on(if self.settings.transparent { self.theme.base } else { self.theme.surface })
    }

    fn frame(&self, g: &mut Grid, r: Rect, title: &str) {
        let st = self.box_style();
        g.fill(r, st);
        g.frame(r, title, st.under(Style::fg(self.theme.muted)), st.under(Style::fg(self.theme.foam).with(BOLD)));
    }

    fn draw_tabs(&self, g: &mut Grid) {
        if self.tabs.len() < 2 {
            return;
        }
        let th = &self.theme;
        let mut x = 0;
        for (i, t) in self.tabs.iter().enumerate() {
            let b = &self.bufs[&self.wins[&t.focus].buf];
            let name = t.diff.as_ref().map_or_else(|| b.name(), |d| d.name());
            let st = if i == self.tab { Style::fg(th.text).with(BOLD).on(th.overlay) } else { Style::fg(th.subtle) };
            x = g.put(
                x,
                0,
                &format!(" {} {name}{} ", i + 1, if b.modified() { " ●" } else { "" }),
                self.page().under(st),
                g.w,
            );
        }
    }

    /// The lines between windows.
    fn draw_borders(&self, g: &mut Grid) {
        let area = self.work_area();
        let wins = self.tabs[self.tab].windows();
        let (mut up, mut flat) = (HashSet::new(), HashSet::new());
        for r in wins.iter().map(|w| self.wins[w].rect) {
            if r.right() < area.right() {
                up.extend((r.y..r.bottom()).map(|y| (r.right(), y)));
            }
            if r.bottom() < area.bottom() {
                flat.extend((r.x..r.right()).map(|x| (x, r.bottom())));
            }
        }
        // The cell where lines cross belongs to no window.
        let cross: Vec<(usize, usize)> = up
            .iter()
            .map(|(x, y)| (*x, y + 1))
            .filter(|(x, y)| {
                *y < area.bottom() && !up.contains(&(*x, *y)) && !wins.iter().any(|w| self.wins[w].rect.has(*x, *y))
            })
            .collect();
        let on = |x: usize, y: usize| up.contains(&(x, y)) || flat.contains(&(x, y)) || cross.contains(&(x, y));
        let st = self.page().under(Style::fg(self.theme.muted));
        for (x, y) in up.iter().chain(&flat).chain(&cross) {
            let (x, y) = (*x, *y);
            let left = x > 0 && (flat.contains(&(x - 1, y)) || cross.contains(&(x - 1, y)));
            let right = flat.contains(&(x + 1, y)) || cross.contains(&(x + 1, y));
            let above = y > 0 && on(x, y - 1) && !flat.contains(&(x, y - 1));
            let below = on(x, y + 1) && !flat.contains(&(x, y + 1));
            let c = if up.contains(&(x, y)) {
                match (left, right) {
                    (true, true) => '┼',
                    (true, false) => '┤',
                    (false, true) => '├',
                    _ => '│',
                }
            } else {
                match (above, below) {
                    (true, true) => '┼',
                    (true, false) => '┴',
                    (false, true) => '┬',
                    _ => '─',
                }
            };
            g.set(x, y, c, st);
        }
        for w in &wins {
            let (r, b) = (self.wins[w].rect, &self.bufs[&self.wins[w].buf]);
            if r.y > area.y && matches!(b.role, Role::List | Role::Scratch) {
                let t = format!(" {} ", b.title);
                g.put(r.x + 1, r.y - 1, &t, st.under(Style::fg(self.theme.foam).with(BOLD)), r.right());
            }
        }
    }

    // ---- the status line

    fn draw_status(&mut self, g: &mut Grid) {
        let th = self.theme;
        let y = self.size.1 - 2;
        let (name, col) = match self.mode {
            Mode::Normal if !self.pending.is_empty() && self.operator_waits() => ("O-Pending", th.rose),
            Mode::Normal => ("Normal", th.rose),
            Mode::Insert => ("Insert", th.foam),
            Mode::Replace => ("Replace", th.pine),
            Mode::Terminal => ("Terminal", th.gold),
            Mode::Visual('v') => ("Visual", th.iris),
            Mode::Visual('V') => ("V-Line", th.iris),
            Mode::Visual(_) => ("V-Block", th.iris),
            Mode::Command => ("Command", th.love),
            Mode::Pick if self.picker.as_ref().is_some_and(|p| p.normal) => ("Normal", th.rose),
            Mode::Pick => ("Insert", th.foam),
        };
        let small = self.size.0 < 80;
        let name = if small { &name[..1] } else { name };
        let count = self.search_count();
        let b = self.buf();
        let mode = Style::fg(th.base).on(col).with(BOLD);
        let info = Style::fg(th.subtle).on(th.overlay);
        let quiet = Style::fg(th.muted).on(th.surface);
        g.fill(Rect::new(0, y, g.w, 1), quiet);
        let mut x = g.put(0, y, &format!(" {name} "), mode, g.w);
        let mut dev: Vec<String> = Vec::new();
        if let Some(r) = self.repo.as_ref().filter(|_| !small) {
            dev.push(format!("{}{}", if self.settings.icons { "\u{e725} " } else { "" }, r.head));
        }
        if !small && !b.hunks.is_empty() {
            let (mut add, mut change, mut del) = (0, 0, 0);
            for h in &b.hunks {
                let both = h.old.len().min(h.new.len());
                (add, change, del) = (add + h.new.len() - both, change + both, del + h.old.len() - both);
            }
            let parts = [('+', add), ('~', change), ('-', del)];
            let v: Vec<String> = parts.iter().filter(|p| p.1 > 0).map(|(c, n)| format!("{c}{n}")).collect();
            dev.push(v.join(" "));
        }
        let mut sev = [0; 5];
        b.diagnostics().for_each(|d| sev[(d.severity as usize).min(4)] += 1);
        let diags: Vec<String> =
            (1..5).filter(|s| sev[*s] > 0).map(|s| format!("{}{}", severity(&th, s as u8).0, sev[s])).collect();
        if !diags.is_empty() {
            dev.push(diags.join(" "));
        }
        if !dev.is_empty() {
            x = g.put(x, y, &format!(" {} ", dev.join("  ")), info, g.w);
        }
        let c = self.cur();
        let vis = to_vis(self.line(), c.col, b.width_of_tab()) + 1;
        let place = format!(" {:>2}:{vis:<2} ", c.line + 1);
        let mut right = vec![(place, mode)];
        if let Some(s) = count {
            right.insert(0, (format!(" {s} "), info));
        }
        if b.is_file() && !small {
            let mut s = String::from(" ");
            if let Some((i, _)) = file_icon(&b.name()).filter(|_| self.settings.icons) {
                s += &format!("{i} ");
            }
            s += b.kind.name;
            for (on, what) in [(b.crlf, "crlf"), (b.latin1, "latin1")] {
                if on {
                    s += &format!(" {what}");
                }
            }
            s.push(' ');
            right.insert(0, (s, info));
        }
        let taken: usize = right.iter().map(|r| text_width(&r.0)).sum();
        let mut name = match &b.path {
            Some(p) => self.short_path(p),
            None => b.name(),
        };
        if b.modified() {
            name += " [+]";
        }
        if b.readonly && b.is_file() {
            name += " [-]";
        }
        let room = g.w.saturating_sub(taken + x + 2);
        g.put(x + 1, y, &fit_end(&name, room), quiet, g.w);
        let mut x = g.w.saturating_sub(taken);
        for (s, st) in right {
            x = g.put(x, y, &s, st, g.w);
        }
    }

    fn operator_waits(&self) -> bool {
        matches!(keymap::parse(&self.pending, 'n'), Parsed::More(n) if n > lead(&self.pending))
    }

    /// The number of the match under the cursor and of all matches.
    fn search_count(&mut self) -> Option<String> {
        let p = self.search.as_ref().filter(|_| self.highlight)?;
        let b = self.buf();
        let key = (b.id, b.version, p.source.clone());
        if self.counted.as_ref().is_none_or(|c| c.0 != key) {
            let hits: Vec<Pos> = p.all(&b.text, 0, b.text.len()).into_iter().map(|h| h.0).collect();
            self.counted = Some((key, hits));
        }
        let hits = &self.counted.as_ref()?.1;
        let at = hits.partition_point(|h| *h <= self.cur());
        Some(format!("{at}/{}", hits.len()))
    }

    /// Notes and the progress of language servers, in the corner.
    fn draw_notes(&self, g: &mut Grid) {
        let th = &self.theme;
        let mut rows: Vec<(String, Rgb)> = self.lsp.progress.values().map(|s| (s.clone(), th.muted)).collect();
        rows.extend(self.notes.iter().map(|n| (n.0.clone(), th.subtle)));
        for (i, (s, c)) in rows.iter().rev().take(8).enumerate() {
            let s = fit(s, g.w / 2);
            let Some(y) = (self.size.1 - 3).checked_sub(i) else { break };
            let x = g.w - text_width(&s) - 1;
            g.put(x - 1, y, &format!(" {s} "), self.page().under(Style::fg(*c)), g.w);
        }
    }

    // ---- the command line

    fn draw_bottom(&mut self, g: &mut Grid) -> Cursor {
        let th = self.theme;
        let y = self.size.1 - 1;
        let page = self.page();
        if let Some(c) = &self.confirm {
            let x = g.put(0, y, &fit_end(&c.text, g.w - 2), page.under(Style::fg(th.gold)), g.w);
            return Some((x + 1, y, Shape::Block));
        }
        if let Some(c) = &self.cmdline {
            let x = g.put(0, y, &c.label, page.under(Style::fg(th.subtle)), g.w / 2);
            let room = g.w - x - 1;
            let at = to_vis(&c.text, c.at, 1);
            let left = (at + 1).saturating_sub(room);
            let l = Line { text: &c.text, base: page, tab: 1, left, ..Line::default() };
            put_line(g, Rect::new(x, y, room, 1), &l, &th);
            if c.items.len() > 1 {
                let stem = x + to_vis(&c.text, c.stem, 1).saturating_sub(left);
                self.draw_menu(g, stem, &c.items, c.item);
            }
            return Some((x + at - left, y, Shape::Bar));
        }
        let keys = show_keys(&self.pending);
        g.put(g.w.saturating_sub(text_width(&keys) + 1), y, &keys, page.under(Style::fg(th.subtle)), g.w);
        if let Some((s, level)) = &self.message {
            let st = page.under(Style::fg(match level {
                Level::Info => th.text,
                Level::Warn => th.gold,
                Level::Error => th.love,
            }));
            let rows = wrap_rich(&s.lines().map(|l| (l.to_string(), vec![])).collect::<Vec<_>>(), g.w - 1);
            // A long message covers the lines above until the next key.
            let n = rows.len().clamp(1, self.size.1 / 2);
            if n > 1 {
                g.fill(Rect::new(0, y + 1 - n, g.w, n), page);
            }
            for (i, r) in rows.iter().take(n).enumerate() {
                g.put(0, y + 1 - n + i, &r.0, st, g.w);
            }
        } else if let Some((r, _)) = &self.recording {
            g.put(0, y, &format!("recording @{r}"), page.under(Style::fg(th.subtle)), g.w);
        }
        None
    }

    /// The words that Tab offers, over the command line.
    fn draw_menu(&self, g: &mut Grid, x: usize, items: &[String], at: Option<usize>) {
        let th = &self.theme;
        let n = items.len().min(self.size.1 / 2);
        let from = at.map_or(0, |a| (a + 1).saturating_sub(n));
        let w = (items.iter().map(|s| text_width(s)).max().unwrap_or(0) + 2).min(g.w);
        let x = x.saturating_sub(1).min(g.w - w);
        for (i, s) in items.iter().enumerate().skip(from).take(n) {
            let y = self.size.1 - 1 - n + i - from;
            let st =
                if at == Some(i) { Style::fg(th.text).on(th.overlay) } else { Style::fg(th.subtle).on(th.surface) };
            g.fill(Rect::new(x, y, w, 1), st);
            g.put(x + 1, y, &fit(s, w - 2), st, x + w);
        }
    }

    // ---- key help

    fn draw_key_help(&mut self, g: &mut Grid) {
        let late = self.pending_since.elapsed().as_millis() as u64 >= KEY_HELP_MS;
        if self.pending.is_empty() || !late {
            return;
        }
        let rows = self.next_keys();
        if rows.is_empty() {
            return;
        }
        let th = self.theme;
        let kw = rows.iter().map(|r| text_width(&r.0)).max().unwrap_or(1);
        let dw = rows.iter().map(|r| text_width(&r.1)).max().unwrap_or(1).min(40);
        let each = kw + dw + 6;
        let columns = (g.w.saturating_sub(4) / each).max(1);
        let h = rows.len().div_ceil(columns).min(self.size.1.saturating_sub(6));
        let r = Rect::new(0, self.size.1 - 2 - (h + 2), g.w, h + 2);
        self.frame(g, r, &show_keys(&self.pending));
        let st = self.box_style();
        for (i, (k, d, group)) in rows.iter().enumerate().take(h * columns) {
            let (x, y) = (2 + (i / h) * each, r.y + 1 + i % h);
            let end = g.w - 1;
            g.put(x + kw - text_width(k), y, k, st.under(Style::fg(th.iris)), end);
            g.put(x + kw + 1, y, "→", st.under(Style::fg(th.subtle)), end);
            g.put(x + kw + 3, y, &fit(d, dw), st.under(Style::fg(if *group { th.foam } else { th.gold })), end);
        }
    }

    /// The keys that can come next: the key, what it does and if more keys follow.
    fn next_keys(&self) -> Vec<(String, String, bool)> {
        let mode = if matches!(self.mode, Mode::Visual(_)) { 'v' } else { 'n' };
        let Parsed::More(n) = keymap::parse(&self.pending, mode) else { return vec![] };
        let head = lead(&self.pending);
        let rest = &self.pending[n..];
        let last = self.pending.last().and_then(|k| k.char());
        let one = |s: &str| fit(s.trim(), 60).replace('\t', " ");
        if rest == [Key::ch('"')] {
            let v = self.regs.list();
            return v.into_iter().map(|(c, r)| (c.to_string(), one(&r.text.replace('\n', "⏎")), false)).collect();
        }
        if matches!(last, Some('\'' | '`')) && rest.len() == 1 {
            let b = self.buf();
            let mut v: Vec<_> = b.marks.iter().map(|(c, p)| (c.to_string(), one(b.text.line(p.line)), false)).collect();
            v.sort();
            return v;
        }
        let waits = n > head;
        if !waits && rest.is_empty() {
            return vec![];
        }
        // After `i` or `a` comes a text object.
        let around = n > 0 && matches!(self.pending[n - 1].char(), Some('i' | 'a')) && (mode == 'v' || waits);
        if around {
            let mut v: Vec<_> =
                crate::object::KINDS.iter().map(|k| (k.0.to_string(), k.1.to_string(), false)).collect();
            if rest.is_empty() {
                v.push(("n".into(), "Next one".into(), true));
                v.push(("l".into(), "Last one".into(), true));
            }
            return v;
        }
        let m = if mode == 'n' && waits { 'o' } else { mode };
        let mut v: Vec<(String, String, bool)> = Vec::new();
        let own = self
            .settings
            .maps
            .iter()
            .filter(|x| x.0 == mode && !waits)
            .map(|x| (&x.1, format!("{} (yours)", show_keys(&x.2))));
        let all = KEYS.iter().filter(|e| e.modes.contains(m)).map(|e| (&e.keys, e.desc.to_string()));
        for (keys, desc) in own.chain(all) {
            if keys.len() <= rest.len() || !keys.starts_with(rest) {
                continue;
            }
            let k = keys[rest.len()].show();
            let more = keys.len() > rest.len() + 1;
            match v.iter_mut().find(|x| x.0 == k) {
                Some(x) if more && x.2 => {}
                Some(_) => {}
                None if more => {
                    let path = &keys[..rest.len() + 1];
                    let name = GROUPS.iter().find(|g| parse_keys(g.0) == path).map(|g| g.1.to_string());
                    let count = KEYS.iter().filter(|e| e.modes.contains(m) && e.keys.starts_with(path)).count();
                    v.push((k, name.unwrap_or_else(|| format!("{count} more")), true));
                }
                None => v.push((k, desc, false)),
            }
        }
        v.sort_by_key(|x| (x.2, x.0.to_lowercase()));
        v
    }

    // ---- boxes

    /// The place of a box near a row of the text: below it when there is room, else above.
    fn near(&self, x: usize, y: usize, w: usize, h: usize) -> Rect {
        let floor = self.size.1 - 2;
        let (below, above) = (floor.saturating_sub(y + 1), y);
        let (top, h) =
            if h <= below || below >= above { (y + 1, h.min(below)) } else { (y - h.min(above), h.min(above)) };
        Rect::new(x.min(self.size.0.saturating_sub(w)), top, w, h)
    }

    fn draw_float(&mut self, g: &mut Grid, x: usize, y: usize) {
        let Some(f) = self.float.take() else { return };
        let max = 84.min(g.w.saturating_sub(4)).max(10);
        let rows = if f.markdown {
            let text: Vec<&str> = f.lines.iter().map(|l| l.0.as_str()).collect();
            self.markdown(&text.join("\n"), max - 4)
        } else {
            let v: Vec<Rich> = f.lines.iter().map(|(s, st)| (s.clone(), vec![(0..s.len(), *st)])).collect();
            wrap_rich(&v, max - 4)
        };
        let w = (rows.iter().map(|r| text_width(&r.0)).max().unwrap_or(0) + 4).max(text_width(&f.title) + 8).min(max);
        let r = self.near(x, y, w, (rows.len() + 2).min(self.size.1 * 2 / 3));
        let top = f.top.min(rows.len().saturating_sub(r.h.saturating_sub(2)));
        self.text_box(g, r, &f.title, &rows[top..]);
        self.float = Some(Float { top, ..f });
    }

    fn text_box(&self, g: &mut Grid, r: Rect, title: &str, rows: &[Rich]) {
        self.frame(g, r, title);
        let i = r.inner();
        for (n, (s, spans)) in rows.iter().take(i.h).enumerate() {
            let l = Line { text: s, base: self.box_style(), spans: spans.clone(), tab: 4, ..Line::default() };
            put_line(g, Rect::new(i.x + 1, i.y + n, i.w.saturating_sub(2), 1), &l, &self.theme);
        }
    }

    /// Markdown as lines with colours. The marks themselves are left out.
    fn markdown(&mut self, s: &str, w: usize) -> Vec<Rich> {
        let th = self.theme;
        let mut out: Vec<Rich> = Vec::new();
        let mut lines = s.lines().peekable();
        while let Some(l) = lines.next() {
            let t = l.trim_start();
            if let Some(lang) = t.strip_prefix("```") {
                let mut code: Vec<&str> = Vec::new();
                while let Some(c) = lines.next_if(|c| !c.trim_start().starts_with("```")) {
                    code.push(c);
                }
                lines.next();
                out.extend(wrap_rich(&self.code(&code.join("\n"), lang.trim()), w));
                continue;
            }
            if t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '_' | '*')) {
                out.push(("─".repeat(w.min(40)), vec![(0..usize::MAX, Style::fg(th.hl_high))]));
                continue;
            }
            // Empty lines do not double.
            if t.is_empty() {
                if out.last().is_some_and(|l| !l.0.is_empty()) {
                    out.push(Rich::default());
                }
                continue;
            }
            let head = t.starts_with('#') && t.trim_start_matches('#').starts_with(' ');
            let (text, mut spans) = inline(if head { t.trim_start_matches('#').trim_start() } else { l }, &th);
            if head {
                spans.insert(0, (0..text.len(), Style::fg(th.foam).with(BOLD)));
            }
            out.extend(wrap_rich(&[(text, spans)], w));
        }
        while out.last().is_some_and(|l| l.0.is_empty()) {
            out.pop();
        }
        out
    }

    fn code(&mut self, s: &str, lang: &str) -> Vec<Rich> {
        let kind = syntax::by_name(lang);
        let text = Text::new(s);
        let mut spans = vec![Vec::new(); text.len()];
        if let Some(name) = syntax::needed(kind).first() {
            if syntax::ready(name).is_none() {
                let name = *name;
                self.spawn(move || {
                    syntax::load(name);
                    Box::new(|ed| ed.dirty = true)
                });
            } else if let Some(mut syn) = Syntax::new(kind, &text) {
                for (i, r) in syn.rows(&text, 0, 0..text.len()).iter().enumerate() {
                    spans[i] = r.iter().filter_map(|(r, n)| Some((r.clone(), self.theme.capture(n)?))).collect();
                }
            }
        }
        text.lines.into_iter().zip(spans).collect()
    }

    fn draw_completion(&mut self, g: &mut Grid, y: usize) {
        let th = self.theme;
        let Some(c) = self.completion.as_mut().filter(|c| !c.shown.is_empty()) else { return };
        let most = 12.min(self.size.1 / 2);
        c.at = c.at.min(c.shown.len() - 1);
        c.top = c.top.min(c.at).max((c.at + 1).saturating_sub(most));
        let Some(c) = &self.completion else { return };
        let rows: Vec<(usize, &crate::complete::Item)> =
            c.shown.iter().enumerate().skip(c.top).take(most).map(|(i, n)| (i, &c.items[*n])).collect();
        let lw = rows.iter().map(|r| text_width(&r.1.label)).max().unwrap_or(0).clamp(8, 40);
        let kw = rows.iter().map(|r| r.1.kind.len()).max().unwrap_or(0);
        let dw = rows.iter().map(|r| text_width(&r.1.detail)).max().unwrap_or(0).min(30);
        let w = lw + kw + dw + 4 + (dw > 0) as usize;
        let (at, scroll, start) = (c.at, c.scroll, c.start);
        let docs = c.items[c.shown[at]].docs.clone().filter(|d| !d.trim().is_empty());
        let win = self.win();
        let edge = win.rect.x + crate::window::gutter(self.buf());
        let vis = to_vis(self.buf().text.line(start.line), start.col, self.buf().width_of_tab());
        let x = edge + if win.wrap { vis % self.text_width(win) } else { vis.saturating_sub(win.left) };
        let r = self.near(x.saturating_sub(1), y, w.min(g.w), rows.len());
        for (k, (i, it)) in rows.iter().enumerate().take(r.h) {
            let (st, on) = (Style::fg(th.subtle).on(th.surface), *i == at);
            let st = if on { Style::fg(th.text).on(th.overlay) } else { st };
            let y = r.y + k;
            g.fill(Rect::new(r.x, y, r.w, 1), st);
            g.put(r.x + 1, y, &fit(&it.label, lw), st, r.right());
            let col = match it.kind {
                "Function" | "Method" | "Constructor" => th.rose,
                "Class" | "Interface" | "Struct" | "Enum" | "TypeParameter" | "Module" => th.foam,
                "Snippet" | "Text" | "Constant" | "EnumMember" => th.gold,
                "Keyword" => th.pine,
                _ => th.iris,
            };
            g.put(r.x + lw + 2, y, it.kind, st.under(Style::fg(col)), r.right());
            g.put(r.x + lw + kw + 3, y, &fit(&it.detail, dw), st.under(Style::fg(th.muted)), r.right());
        }
        let Some(docs) = docs else { return };
        let right = g.w.saturating_sub(r.right());
        let (room, side) = if right >= 30 || right >= r.x { (right, true) } else { (r.x, false) };
        if room < 24 {
            return;
        }
        let rows = self.markdown(&docs, room.min(70) - 4);
        let w = (rows.iter().map(|r| text_width(&r.0)).max().unwrap_or(0) + 4).min(room.min(70));
        let floor = self.size.1 - 2;
        let h = (rows.len() + 2).min(16).min(floor);
        let top = r.y.min(floor - h);
        let b = Rect::new(if side { r.right() } else { r.x - w }, top, w, h);
        let from = scroll.min(rows.len().saturating_sub(h - 2));
        if let Some(c) = &mut self.completion {
            c.scroll = from;
        }
        self.text_box(g, b, "", &rows[from..]);
    }

    // ---- the picker

    fn draw_picker(&mut self, g: &mut Grid) -> Cursor {
        let mut p = self.picker.take()?;
        let th = self.theme;
        let (sw, sh) = self.size;
        let list;
        let ask;
        let mut look = None;
        if p.small {
            let w = 80.min(sw * 9 / 10);
            let h = (p.items.len().max(1) + 2).min(sh.saturating_sub(8)).max(3);
            let (x, y) = ((sw - w) / 2, sh.saturating_sub(h + 3) / 3);
            ask = Rect::new(x, y, w, 3);
            list = Rect::new(x, y + 3, w, h);
        } else {
            let (w, h) = ((sw * 8 / 10).max(sw.min(60)), (sh * 9 / 10).max(sh.min(10)));
            let head = h.saturating_sub(3);
            let (x, y) = ((sw - w) / 2, (sh - h) / 2);
            let side = match w {
                _ if !p.has_preview() || sw < 120 => 0,
                0..150 => w / 2,
                150..200 => 80,
                _ => 120,
            };
            ask = Rect::new(x, y + head, w - side, 3);
            list = Rect::new(x, y, w - side, head);
            if side > 0 {
                look = Some(Rect::new(x + w - side, y, side, h));
            }
        }
        self.frame(g, list, if p.small { "" } else { "Results" });
        self.frame(g, ask, &p.title);
        let st = self.box_style();
        let r = list.inner();
        p.sel = p.sel.min(p.hits.len().saturating_sub(1));
        p.top = p.top.min(p.sel).max((p.sel + 1).saturating_sub(r.h.max(1)));
        let rows: Vec<u32> = p.hits.iter().skip(p.top).take(r.h).copied().collect();
        for (k, i) in rows.into_iter().enumerate() {
            // The best result is next to the prompt.
            let y = if p.small { r.y + k } else { r.bottom() - 1 - k };
            let on = p.top + k == p.sel;
            let marks = p.marks(i);
            let marked = p.marked.contains(&i);
            let it = &p.items[i as usize];
            let base = if on {
                st.under(Style::fg(th.text).with(BOLD)).on(th.overlay)
            } else {
                st.under(Style::fg(th.subtle))
            };
            g.fill(Rect::new(r.x, y, r.w, 1), base);
            let mut x = g.put(r.x, y, if on { ">" } else { " " }, base.under(Style::fg(th.rose)), r.right());
            x = g.put(x, y, if marked { "+" } else { " " }, base.under(Style::fg(th.iris)), r.right());
            if it.severity > 0 {
                let (c, col) = severity(&th, it.severity);
                x = g.put(x, y, &format!("{c} "), base.under(Style::fg(col)), r.right());
            }
            if let Some(path) = it.path.as_ref().filter(|_| self.settings.icons) {
                let (icon, col) = file_icon(&path.file_name().unwrap_or_default().to_string_lossy())
                    .unwrap_or(("\u{f15b}", th.muted));
                x = g.put(x, y, icon, base.under(Style::fg(col)), r.right());
                x += 1;
            }
            let note = fit(&it.note, r.w / 2);
            let end = r.right().saturating_sub(if note.is_empty() { 0 } else { text_width(&note) + 2 });
            // A long path keeps its end, where the file name is.
            let whole = it.path.is_some() && it.lead == 0;
            let skip = if whole { text_width(&it.text).saturating_sub(end.saturating_sub(x)) } else { 0 };
            let (mut n, mut seen) = (0u32, 0);
            for c in it.text.graphemes(true) {
                let hot = marks.binary_search(&n).is_ok();
                let lead = (n as usize) < it.lead;
                n += c.chars().count() as u32;
                seen += width(c);
                if skip > 0 && seen <= skip + 1 {
                    if seen == 1 {
                        x = g.put(x, y, "…", base, end);
                    }
                    continue;
                }
                let one = if c == "\t" { " " } else { c };
                let col = if hot {
                    Some(th.rose)
                } else if lead {
                    Some(th.foam)
                } else {
                    None
                };
                let one_st = col.map_or(base, |c| base.under(Style::fg(c)));
                if x + width(one) > end {
                    break;
                }
                x = g.put_one(x, y, one, one_st);
            }
            if !note.is_empty() {
                g.put(end + 1, y, &note, base.under(Style::fg(th.muted)), r.right());
            }
        }
        if p.hits.is_empty() && !p.loading && !p.query.is_empty() {
            let y = if p.small { r.y } else { r.bottom() - 1 };
            g.put(r.x + 2, y, "Nothing found", st.under(Style::fg(th.muted)), r.right());
        }
        if let (Some(r), Some(v)) = (look, &mut p.preview) {
            let title = v.name();
            self.frame(g, r, &title);
            let r = r.inner();
            let from = v.top.min(v.text.last());
            let lines = from..(from + r.h).min(v.text.len());
            let syn = v.syntax.as_mut().map(|s| s.rows(&v.text, 0, lines.clone()));
            for n in lines.clone() {
                let mut l = Line { text: v.text.line(n), base: st, tab: 4, ..Line::default() };
                if v.line == Some(n) {
                    l.base = l.base.on(th.overlay);
                }
                if let Some(row) = syn.as_ref().and_then(|s| s.get(n - from)) {
                    l.spans = row.iter().filter_map(|(r, c)| Some((r.clone(), th.capture(c)?))).collect();
                }
                put_line(g, Rect::new(r.x, r.y + n - from, r.w, 1), &l, &th);
            }
        } else if let Some(r) = look {
            self.frame(g, r, "Preview");
        }
        let a = ask.inner();
        let count =
            if p.loading { format!("{} …", p.hits.len()) } else { format!("{} / {}", p.hits.len(), p.items.len()) };
        let cw = text_width(&count) + 1;
        let x = g.put(a.x, a.y, "> ", st.under(Style::fg(th.subtle)), a.right());
        g.put(a.right().saturating_sub(cw), a.y, &count, st.under(Style::fg(th.muted)), a.right());
        let room = a.right().saturating_sub(cw + 1 + x).max(1);
        let at = to_vis(&p.query, p.at, 1);
        let left = (at + 1).saturating_sub(room);
        put_line(
            g,
            Rect::new(x, a.y, room, 1),
            &Line { text: &p.query, base: st, tab: 1, left, ..Line::default() },
            &th,
        );
        let shape = if p.normal { Shape::Block } else { Shape::Bar };
        self.picker = Some(p);
        Some((x + at - left, a.y, shape))
    }
}

/// How many keys at the start are a count and a register.
fn lead(keys: &[Key]) -> usize {
    let digits = |from: usize| {
        let d = |k: &Key, first: bool| k.char().is_some_and(|c| c.is_ascii_digit() && !(first && c == '0'));
        keys[from..].iter().enumerate().take_while(|(i, k)| d(k, *i == 0)).count()
    };
    let n = digits(0);
    if keys.get(n) == Some(&Key::ch('"')) && keys.len() > n + 1 { n + 2 + digits(n + 2) } else { n }
}

/// Breaks lines at spaces and keeps the colours.
fn wrap_rich(rows: &[Rich], max: usize) -> Vec<Rich> {
    let max = max.max(4);
    let mut out = Vec::new();
    for (s, spans) in rows {
        let mut from = 0;
        loop {
            let mut end = from;
            let mut w = 0;
            let mut space = None;
            for (i, c) in s[from..].grapheme_indices(true) {
                let cw = if c == "\t" { 4 } else { width(c) };
                if w + cw > max {
                    break;
                }
                w += cw;
                end = from + i + c.len();
                if c == " " && from + i > from {
                    space = Some(end);
                }
            }
            if end < s.len() && !s[end..].starts_with(' ') {
                end = space.unwrap_or(end);
            }
            let cut = |r: &Span| {
                let (a, b) = (r.0.start.max(from).min(end), r.0.end.min(end).max(from));
                (a < b).then(|| (a - from..b - from, r.1))
            };
            out.push((s[from..end].to_string(), spans.iter().filter_map(cut).collect()));
            from = end;
            while s[from..].starts_with(' ') {
                from += 1;
            }
            if from >= s.len() || end == 0 {
                break;
            }
        }
    }
    out
}

/// Code, bold text and links of a line of Markdown.
fn inline(s: &str, th: &crate::color::Theme) -> Rich {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let closed = |open: &str| {
            let t = rest.strip_prefix(open)?;
            let n = t.find(open).filter(|n| *n > 0)?;
            Some((&t[..n], &t[n + open.len()..]))
        };
        let from = out.len();
        if c == '\\' && rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) {
            out.push_str(&rest[1..2]);
            rest = &rest[2..];
        } else if let Some((t, after)) = closed("`") {
            out.push_str(t);
            spans.push((from..out.len(), Style::fg(th.gold)));
            rest = after;
        } else if let Some((t, after)) = closed("**").or_else(|| closed("__")) {
            let (t, inner) = inline(t, th);
            out.push_str(&t);
            spans.push((from..out.len(), Style::default().with(BOLD)));
            spans.extend(inner.into_iter().map(|(r, s)| (r.start + from..r.end + from, s)));
            rest = after;
        } else if c == '*'
            && !out.ends_with(|c: char| c.is_alphanumeric())
            && let Some((t, after)) = closed("*").filter(|(t, _)| t.trim() == *t)
        {
            let (t, inner) = inline(t, th);
            out.push_str(&t);
            spans.extend(inner.into_iter().map(|(r, s)| (r.start + from..r.end + from, s)));
            rest = after;
        } else if c == '['
            && let Some((t, after)) = rest[1..].split_once("](")
            && !t.contains(['[', ']'])
            && let Some((_, after)) = after.split_once(')')
        {
            out.push_str(t);
            spans.push((from..out.len(), Style::fg(th.iris).with(UNDERLINE)));
            rest = after;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    (out, spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_loses_its_marks_and_wraps_at_spaces() {
        let th = crate::color::THEMES[0];
        let (s, v) = inline("Use `a_b` or **c** *in* [docs](https://x.y) \\_z", &th);
        assert_eq!(s, "Use a_b or c in docs _z");
        assert_eq!(v[0].0, 4..7);
        let rows = wrap_rich(&[(s, v)], 12);
        let text: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(text, ["Use a_b or c", "in docs _z"]);
        assert_eq!(rows[1].1.last().unwrap().0, 3..7);
    }
}
