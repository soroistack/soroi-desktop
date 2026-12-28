//! Windows that hold lists and plain text, and the keys of all panels.

use crate::buffer::{BufId, Buffer, Role};
use crate::color::{Rgb, Style};
use crate::editor::{Editor, ListItem};
use crate::key::{Code, Key};
use crate::text::{Text, pos};
use crate::window::WinId;

/// A row of the file tree or of the changed files, for the window to draw.
#[derive(Default)]
pub struct Row {
    pub depth: usize,
    /// A folder or a commit that opens.
    pub open: Option<bool>,
    pub icon: Option<(&'static str, Rgb)>,
    /// The short name of a commit.
    pub hash: String,
    pub name: String,
    pub colour: Rgb,
    pub strong: bool,
    /// Quiet text after the name.
    pub note: String,
    /// Small parts at the right edge.
    pub right: Vec<(String, Rgb)>,
}

impl Row {
    /// The row as text, for searches and copies.
    fn text(&self) -> String {
        let hash = if self.hash.is_empty() { String::new() } else { format!("{} ", self.hash) };
        format!("{}{hash}{}", "  ".repeat(self.depth), self.name.replace('\n', "?"))
    }
}

impl Editor {
    /// Writes the text of a panel that the window draws from rows.
    pub fn fill_panel(&mut self, id: BufId, rows: &[Row]) {
        if let Some(b) = self.bufs.get_mut(&id) {
            b.text = Text { lines: rows.iter().map(Row::text).collect() };
            b.version += 1;
        }
        self.dirty = true;
    }

    pub fn panel_rows(&self, role: Role) -> &[Row] {
        match role {
            Role::Tree => &self.tree.shown,
            Role::DiffFiles => self.diff().map_or(&[], |d| &d.shown),
            _ => &[],
        }
    }

    /// The window of this tab that shows a kind of panel.
    pub fn panel_window(&self, role: Role) -> Option<WinId> {
        self.tabs[self.tab].windows().into_iter().find(|w| {
            let w = &self.wins[w];
            w.side.is_none() && self.bufs[&w.buf].role == role
        })
    }

    /// Shows text in a panel at the bottom and goes there.
    fn dock_text(&mut self, role: Role, title: &str, text: &str) -> usize {
        let id = self.add_buffer(|id| Buffer::new(id, role, title, text));
        let win = match self.panel_window(role) {
            Some(w) => {
                let old = self.wins[&w].buf;
                if let Some(x) = self.wins.get_mut(&w) {
                    x.buf = id;
                    (x.cur, x.top, x.want) = (pos(0, 0), 0, 0);
                }
                self.drop_empty(old);
                w
            }
            None => {
                let w = self.add_window(id);
                self.dock(w, false);
                w
            }
        };
        self.focus(win);
        id
    }

    pub fn show_text(&mut self, title: &str, text: &str) {
        if text.is_empty() {
            return self.say(format!("{title}: nothing"));
        }
        self.dock_text(Role::Scratch, title, text);
    }

    /// Shows places. Enter goes to one, `:cn` and `:cp` walk through them.
    pub fn show_list(&mut self, title: &str, items: Vec<ListItem>) {
        if items.is_empty() {
            return self.say(format!("{title}: nothing"));
        }
        let mut text = String::new();
        let mut spans = Vec::new();
        for i in &items {
            let path = self.short_path(&i.path);
            let at = format!("{}:{}", i.at.line + 1, i.at.col + 1);
            let line = format!("{path}  {at}  {}", i.text.lines().next().unwrap_or(""));
            let n = path.len();
            let colour = match i.severity {
                1 => self.theme.love,
                2 => self.theme.gold,
                3 => self.theme.foam,
                4 => self.theme.iris,
                _ => self.theme.text,
            };
            spans.push(vec![
                (0..n, Style::fg(self.theme.foam)),
                (n..n + 2 + at.len(), Style::fg(self.theme.muted)),
                (n + 2 + at.len()..line.len(), Style::fg(colour)),
            ]);
            text += &line;
            text.push('\n');
        }
        let id = self.dock_text(Role::List, title, &text);
        if let Some(b) = self.bufs.get_mut(&id) {
            b.spans = spans;
        }
        self.list = items;
        self.list_at = 0;
    }

    pub fn close_list(&mut self) {
        if let Some(w) = self.panel_window(Role::List) {
            self.close_window(w);
        }
    }

    pub fn list_step(&mut self, by: isize) {
        let to = self.list_at.saturating_add_signed(by);
        if self.list.is_empty() || to >= self.list.len() || (by < 0 && self.list_at == 0) {
            return self.say("No more places in the list");
        }
        self.list_go(to);
    }

    fn list_go(&mut self, i: usize) {
        let Some(item) = self.list.get(i).cloned() else { return };
        self.list_at = i;
        if let Some(w) = self.panel_window(Role::List).and_then(|w| self.wins.get_mut(&w)) {
            w.cur = pos(i, 0);
        }
        self.focus_file_window();
        self.push_jump();
        if self.open(&item.path) {
            let b = self.buf_id();
            self.go(b, item.at);
        }
    }

    /// Runs the own keys of the panels. False sends the key on to normal mode.
    pub fn panel_key(&mut self, k: Key) -> bool {
        let role = self.buf().role;
        let enter = matches!(k.code, Code::Enter) || k == Key::ch('o');
        match role {
            Role::File => self.diff().is_some() && self.diff_key(k),
            Role::Scratch if self.win().side.is_some() => self.diff_key(k),
            Role::Tree => self.tree_key(k),
            Role::DiffFiles => self.files_key(k),
            Role::Graph => self.graph_key(k),
            Role::List if enter => {
                self.list_go(self.cur().line);
                true
            }
            Role::Terminal => self.terminal_key(k),
            Role::List | Role::Scratch if k == Key::ch('q') => {
                let w = self.win_id();
                self.close_window(w);
                true
            }
            _ => false,
        }
    }
}
