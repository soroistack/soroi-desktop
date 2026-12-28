//! Clicks, drags and the wheel.

use std::time::{Duration, Instant};

use crate::buffer::Role;
use crate::editor::{Editor, Mode};
use crate::key::Key;
use crate::text::{Pos, word_at};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Down(Button),
    Up(Button),
    Drag(Button),
    Moved,
    ScrollUp,
    ScrollDown,
}

/// What the mouse did at a cell of the work area.
#[derive(Clone, Copy, Debug)]
pub struct MouseEvent {
    pub kind: Kind,
    pub x: usize,
    pub y: usize,
}

impl Editor {
    pub fn mouse(&mut self, e: MouseEvent) {
        let (x, y) = (e.x, e.y);
        let wheel: isize = match e.kind {
            Kind::ScrollUp => -3,
            Kind::ScrollDown => 3,
            _ => 0,
        };
        self.dirty |= wheel != 0 || matches!(e.kind, Kind::Down(_) | Kind::Drag(_));
        if self.picker.is_some() || self.cmdline.is_some() || self.confirm.is_some() {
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
            (Kind::Down(Button::Left), Some(w)) => {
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
            (Kind::Drag(Button::Left), Some(w)) if w == self.win_id() && self.drag => {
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

    /// The window has the focus again: other programs can have changed the files.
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
