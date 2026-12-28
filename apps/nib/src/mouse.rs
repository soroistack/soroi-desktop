//! Clicks, drags and the wheel.

use std::time::{Duration, Instant};

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind as Kind};

use crate::buffer::Role;
use crate::editor::{Editor, Mode};
use crate::key::Key;
use crate::text::{Pos, word_at};

impl Editor {
    pub fn mouse(&mut self, e: MouseEvent) {
        let (x, y) = (e.column as usize, e.row as usize);
        let wheel: isize = match e.kind {
            Kind::ScrollUp => -3,
            Kind::ScrollDown => 3,
            _ => 0,
        };
        self.dirty |= wheel != 0 || matches!(e.kind, Kind::Down(_) | Kind::Drag(_));
        if let Some(p) = &self.picker {
            let by = if p.small { wheel.signum() } else { -wheel.signum() };
            return self.picker_step(by);
        }
        if self.cmdline.is_some() || self.confirm.is_some() {
            return;
        }
        let hit = self.tabs[self.tab].windows().into_iter().find(|w| self.wins[w].rect.has(x, y));
        if let Some(w) = hit
            && self.terminal_mouse(w, &e)
        {
            return;
        }
        if wheel != 0 {
            if let Some(w) = hit {
                self.scroll_by(w, wheel);
            }
            return;
        }
        match (e.kind, hit) {
            (Kind::Down(MouseButton::Left), Some(w)) => {
                self.float = None;
                if self.mode == Mode::Terminal {
                    self.mode = Mode::Normal;
                } else if self.mode != Mode::Insert || w != self.win_id() {
                    self.key(Key::ESC);
                }
                self.focus(w);
                let p = self.at_cell(w, x, y);
                self.click(p);
            }
            (Kind::Down(MouseButton::Left), None) if y == 0 && self.tabs.len() > 1 => {
                let mut end = 0;
                for (i, t) in self.tabs.iter().enumerate() {
                    let b = &self.bufs[&self.wins[&t.focus].buf];
                    let name = t.diff.as_ref().map_or_else(|| b.name(), |d| d.name());
                    end += crate::grid::text_width(&name) + 4 + if b.modified() { 2 } else { 0 };
                    if x < end {
                        return self.go_tab(i);
                    }
                }
            }
            (Kind::Drag(MouseButton::Left), Some(w)) if w == self.win_id() && self.drag => {
                let p = self.at_cell(w, x, y);
                if p != self.cur() && self.mode == Mode::Normal {
                    self.anchor = self.cur();
                    self.mode = Mode::Visual('v');
                }
                self.set_cur(p);
            }
            (Kind::Up(_), _) => self.drag = false,
            _ => {}
        }
    }

    fn click(&mut self, p: Pos) {
        let again = self.clicked.is_some_and(|(at, t)| at == p && t.elapsed() < Duration::from_millis(400));
        self.clicked = Some((p, Instant::now()));
        self.drag = true;
        self.set_cur(p);
        self.fix_cursors();
        if !again {
            return;
        }
        if !matches!(self.buf().role, Role::File | Role::Scratch) {
            return self.key(Key::ENTER);
        }
        if let Some((a, b)) = word_at(self.line(), p.col).filter(|w| w.0 <= p.col) {
            self.key(Key::ESC);
            self.anchor = Pos { line: p.line, col: a };
            self.mode = Mode::Visual('v');
            self.set_cur(Pos { line: p.line, col: crate::text::prev_col(self.line(), b) });
        }
    }

    /// The terminal has the focus again: other programs can have changed the files.
    pub fn came_back(&mut self) {
        self.focused = true;
        self.dirty = true;
        self.check_disk();
        self.refresh_repo();
        self.refresh_diff();
        let shown: Vec<usize> = self.wins.values().map(|w| w.buf).collect();
        for b in shown {
            self.refresh_base(b);
        }
    }
}
