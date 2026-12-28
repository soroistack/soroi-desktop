//! The file tree at the left.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use crate::buffer::{Buffer, Role};
use crate::color::{BOLD, Style};
use crate::editor::Editor;
use crate::git;
use crate::key::{Code, Key};
use crate::text::pos;

#[derive(Default)]
pub struct Tree {
    pub root: PathBuf,
    open: HashSet<PathBuf>,
    rows: Vec<Row>,
    /// Git state per path. Folders carry the state of what is in them.
    pub status: HashMap<PathBuf, char>,
    ignored: HashSet<PathBuf>,
    /// Paths to paste, and if they move.
    clip: Option<(bool, PathBuf)>,
    hide: bool,
    /// When the open folders and the git index last changed.
    seen: Option<SystemTime>,
}

struct Row {
    path: PathBuf,
    dir: bool,
}

struct Item {
    path: PathBuf,
    name: String,
    dir: bool,
}

fn list(dir: &Path) -> Vec<Item> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<Item> = rd
        .flatten()
        .map(|e| {
            let path = e.path();
            Item { name: e.file_name().to_string_lossy().into_owned(), dir: path.is_dir(), path }
        })
        .collect();
    v.sort_by_cached_key(|i| (!i.dir, i.name.to_lowercase()));
    v
}

impl Editor {
    pub fn toggle_tree(&mut self) {
        match self.panel_window(Role::Tree) {
            Some(w) if w == self.win_id() => self.close_window(w),
            Some(w) => {
                self.reveal();
                self.focus(w);
            }
            None => {
                self.open_tree();
                self.reveal();
                if let Some(w) = self.panel_window(Role::Tree) {
                    self.focus(w);
                }
            }
        }
    }

    pub fn open_tree(&mut self) {
        if self.tree.root.as_os_str().is_empty() {
            self.tree.root = self.cwd.clone();
        }
        let id = match self.bufs.values().find(|b| b.role == Role::Tree) {
            Some(b) => b.id,
            None => self.add_buffer(|id| Buffer::new(id, Role::Tree, "Files", "")),
        };
        let w = self.add_window(id);
        if let Some(w) = self.wins.get_mut(&w) {
            w.fixed = Some(self.settings.tree_width);
            w.wrap = false;
        }
        self.dock(w, true);
        self.fill_tree();
        self.refresh_repo();
    }

    pub fn tree_root(&mut self) {
        self.tree.root = self.cwd.clone();
        self.fill_tree();
    }

    fn fill_tree(&mut self) {
        let Some(id) = self.bufs.values().find(|b| b.role == Role::Tree).map(|b| b.id) else { return };
        let th = self.theme;
        let here: HashMap<usize, PathBuf> = self
            .wins
            .values()
            .filter(|w| w.buf == id)
            .filter_map(|w| Some((w.id, self.tree.rows.get(w.cur.line)?.path.clone())))
            .collect();
        let icons = self.settings.icons;
        let mut text = crate::settings::tilde(&self.tree.root);
        let mut spans = vec![vec![(0..text.len(), Style::fg(th.iris).with(BOLD))]];
        let mut rows = vec![Row { path: self.tree.root.clone(), dir: true }];
        // Folders that still have entries to show, with the guide lines in front of them.
        let mut stack = vec![(list(&self.tree.root).into_iter().peekable(), String::new(), 0)];
        while let Some((items, lead, depth)) = stack.last_mut() {
            let Some(i) = items.next() else {
                stack.pop();
                continue;
            };
            let dim = i.name.starts_with('.') || self.tree.ignored.contains(&i.path);
            if (self.tree.hide && dim) || i.name == ".git" {
                continue;
            }
            let last = items.peek().is_none();
            let guide = match *depth {
                0 => String::new(),
                _ => format!("{lead}{}", if last { "└ " } else { "│ " }),
            };
            let deeper = match *depth {
                0 => String::new(),
                _ => format!("{lead}{}", if last { "  " } else { "│ " }),
            };
            let depth = *depth + 1;
            let open = i.dir && self.tree.open.contains(&i.path);
            let state = self.tree.status.get(&i.path).copied();
            let colour = match state {
                _ if dim => th.muted,
                Some('?') => th.gold,
                Some('A') => th.foam,
                Some('D') => th.love,
                Some('U') => th.love,
                Some(_) => th.rose,
                None if i.dir => th.foam,
                None => th.text,
            };
            let (icon, ic) = match (icons, i.dir) {
                (false, true) => (if open { "▾ " } else { "▸ " }.to_string(), th.foam),
                (false, false) => ("  ".to_string(), th.text),
                (true, true) => (if open { "\u{e5fe} " } else { "\u{e5ff} " }.to_string(), th.foam),
                (true, false) => {
                    let (g, c) = crate::icons::file_icon(&i.name).unwrap_or(("\u{f15b}", th.muted));
                    (format!("{g} "), c)
                }
            };
            let line = format!(" {guide}{icon}{}", i.name);
            let (a, b) = (1 + guide.len(), 1 + guide.len() + icon.len());
            spans.push(vec![
                (0..a, Style::fg(th.muted)),
                (a..b, Style::fg(if dim { th.muted } else { ic })),
                (b..line.len(), Style::fg(colour)),
            ]);
            text.push('\n');
            text += &line.replace('\n', "?");
            rows.push(Row { path: i.path.clone(), dir: i.dir });
            if open {
                stack.push((list(&i.path).into_iter().peekable(), deeper, depth));
            }
        }
        self.tree.rows = rows;
        if let Some(b) = self.bufs.get_mut(&id) {
            b.text = crate::text::Text::new(&text);
            b.version += 1;
            b.spans = spans;
        }
        // Every tree keeps its cursor on the same path.
        for (w, path) in here {
            let line = self.tree.rows.iter().position(|r| r.path == path);
            if let Some(w) = self.wins.get_mut(&w) {
                w.cur = pos(line.unwrap_or(w.cur.line.min(self.tree.rows.len() - 1)), 0);
            }
        }
        self.tree.seen = Some(self.tree_time());
        self.dirty = true;
    }

    fn tree_time(&self) -> SystemTime {
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let index = self.repo.as_ref().map(|r| r.dir.join("index"));
        let dirs = self.tree.open.iter().map(PathBuf::as_path).chain([self.tree.root.as_path()]);
        dirs.chain(index.as_deref()).filter_map(time).max().unwrap_or(SystemTime::UNIX_EPOCH)
    }

    /// Reads the folders again when something in them changed.
    pub fn check_tree(&mut self) {
        if self.panel_window(Role::Tree).is_some() && self.tree.seen != Some(self.tree_time()) {
            self.fill_tree();
            self.refresh_repo();
        }
    }

    /// Reads the git state of the files on a thread.
    pub fn tree_status(&mut self) {
        if !self.bufs.values().any(|b| b.role == Role::Tree) {
            return;
        }
        let Some(r) = self.repo.clone() else { return };
        self.spawn(move || {
            let mut status = HashMap::new();
            for (xy, path, _) in git::status(&r.root) {
                let c = match xy.trim().chars().next().unwrap_or(' ') {
                    _ if xy.contains('U') => 'U',
                    // Changed after staging counts as changed.
                    _ if xy.ends_with('M') => 'M',
                    c => c,
                };
                let staged = !xy.starts_with([' ', '?', 'U']) && xy.ends_with(' ');
                let c = if staged && c == 'M' { 'S' } else { c };
                let full = r.root.join(path);
                for up in full.ancestors().skip(1).take_while(|a| a.starts_with(&r.root)) {
                    status.entry(up.to_path_buf()).or_insert(c);
                }
                status.insert(full, c);
            }
            let args = ["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"];
            let out = git::text(&r.root, &args).unwrap_or_default();
            let ignored: HashSet<PathBuf> =
                out.split('\0').filter(|p| !p.is_empty()).map(|p| r.root.join(p.trim_end_matches('/'))).collect();
            Box::new(move |ed| {
                if ed.tree.status != status || ed.tree.ignored != ignored {
                    ed.tree.status = status;
                    ed.tree.ignored = ignored;
                    ed.fill_tree();
                }
            })
        });
    }

    /// Keeps the tree on the file in the current window.
    pub fn tree_follow(&mut self) {
        if self.buf().is_file() && self.buf().path.is_some() && self.panel_window(Role::Tree).is_some() {
            self.reveal();
        }
    }

    fn reveal(&mut self) {
        let Some(path) = self.buf().path.clone().filter(|_| self.buf().is_file()) else { return };
        if !path.starts_with(&self.tree.root) {
            return;
        }
        let up: Vec<PathBuf> =
            path.ancestors().skip(1).take_while(|a| *a != self.tree.root).map(Path::to_path_buf).collect();
        if up.iter().any(|u| !self.tree.open.contains(u)) || !self.tree.rows.iter().any(|r| r.path == path) {
            self.tree.open.extend(up);
            self.fill_tree();
        }
        self.tree_to(&path);
    }

    fn tree_to(&mut self, path: &Path) {
        let line = self.tree.rows.iter().position(|r| r.path == path);
        let w = self.panel_window(Role::Tree).and_then(|w| self.wins.get_mut(&w));
        if let (Some(l), Some(w)) = (line, w) {
            w.cur = pos(l, 0);
            let h = w.rect.h;
            if l < w.top || l >= w.top + h {
                w.top = l.saturating_sub(h / 2);
            }
        }
    }

    pub fn tree_key(&mut self, k: Key) -> bool {
        let at = self.cur().line;
        let Some((path, dir)) = self.tree.rows.get(at).map(|r| (r.path.clone(), r.dir)) else { return false };
        let folder = if dir && (at == 0 || self.tree.open.contains(&path)) {
            path.clone()
        } else {
            path.parent().unwrap_or(&path).to_path_buf()
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let c = match k.code {
            Code::Enter => '\n',
            Code::Backspace => '\u{8}',
            _ => match k.char() {
                Some(c) => c,
                None => return false,
            },
        };
        match c {
            '\\' | 'q' => {
                let w = self.win_id();
                self.close_window(w);
            }
            '\n' | ' ' | 'l' if dir => {
                if at > 0 && !self.tree.open.remove(&path) {
                    self.tree.open.insert(path);
                }
                self.fill_tree();
            }
            '\n' | 'l' => drop(self.open(&path)),
            ' ' => {}
            's' | 'S' | 't' if !dir => {
                self.focus_file_window();
                if c == 't' {
                    let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                    self.new_tab(b);
                } else {
                    self.split(c == 's');
                }
                self.open(&path);
            }
            'h' | 'C' => {
                // Closes the open folder, or the one around the cursor.
                let shut = if dir && self.tree.open.contains(&path) { path } else { folder };
                self.tree.open.remove(&shut);
                self.fill_tree();
                self.tree_to(&shut);
            }
            'z' => {
                self.tree.open.clear();
                self.fill_tree();
            }
            'R' => {
                self.fill_tree();
                self.refresh_repo();
            }
            'H' => {
                self.tree.hide = !self.tree.hide;
                self.fill_tree();
            }
            'o' => crate::normal::open_outside(&path.to_string_lossy()),
            '\u{8}' => {
                if let Some(up) = self.tree.root.parent().map(Path::to_path_buf) {
                    let old = std::mem::replace(&mut self.tree.root, up);
                    self.tree.open.insert(old.clone());
                    self.fill_tree();
                    self.tree_to(&old);
                }
            }
            '.' if dir => {
                self.tree.root = path;
                self.fill_tree();
                self.win_mut().cur = pos(0, 0);
            }
            'a' | 'A' => {
                let lead = self.lead(&folder);
                let label = if c == 'a' { "New file (end with / for a folder)" } else { "New folder" };
                self.prompt(label, &lead, move |ed, s| {
                    let to = ed.tree.root.join(s.trim_end_matches('/'));
                    if to.exists() {
                        return ed.error(format!("{s} exists already"));
                    }
                    let done = if c == 'A' || s.ends_with('/') {
                        std::fs::create_dir_all(&to)
                    } else {
                        to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&to, ""))
                    };
                    ed.tree_done(done, &to);
                    if to.is_file() {
                        ed.open(&to);
                    }
                });
            }
            'd' if at > 0 => self.ask(format!("Move {name} to the trash?  y / n"), move |ed, c| {
                if c == 'y' {
                    match trash(&path) {
                        Ok(()) => {
                            let gone: Vec<usize> = ed
                                .bufs
                                .values()
                                .filter(|b| {
                                    b.is_file()
                                        && !b.modified()
                                        && b.path.as_deref().is_some_and(|p| p.starts_with(&path))
                                })
                                .map(|b| b.id)
                                .collect();
                            for id in gone {
                                ed.close_buffer(id, false);
                            }
                            ed.fill_tree();
                            ed.refresh_repo();
                        }
                        Err(e) => ed.error(e),
                    }
                }
            }),
            'r' if at > 0 => {
                self.prompt("Rename to", &name, move |ed, s| ed.tree_move(&path, &path.with_file_name(s)));
            }
            'm' if at > 0 => {
                let lead = self.lead(&path);
                self.prompt("Move to", &lead, move |ed, s| {
                    let to = ed.tree.root.join(s);
                    ed.tree_move(&path, &to);
                });
            }
            'c' if at > 0 => {
                let lead = self.lead(&path);
                self.prompt("Copy to", &lead, move |ed, s| {
                    let to = ed.tree.root.join(s);
                    ed.tree_copy(&path, &to);
                });
            }
            'y' | 'x' if at > 0 => {
                self.say(format!("{name}: p puts it into a folder"));
                self.tree.clip = Some((c == 'x', path));
            }
            'p' => {
                let Some((cut, from)) = self.tree.clip.clone() else { return true };
                let file = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let to = folder.join(&file);
                if to.exists() || from == to {
                    let lead = self.lead(&to);
                    self.prompt("It exists already. New name", &lead, move |ed, s| {
                        let to = ed.tree.root.join(s);
                        if cut { ed.tree_move(&from, &to) } else { ed.tree_copy(&from, &to) }
                    });
                } else if cut {
                    self.tree.clip = None;
                    self.tree_move(&from, &to);
                } else {
                    self.tree_copy(&from, &to);
                }
            }
            'Y' => {
                let s = path.strip_prefix(&self.cwd).unwrap_or(&path).display().to_string();
                self.say(format!("Copied {s}"));
                self.regs.yank(None, crate::register::Reg { text: s, shape: crate::register::Shape::Chars });
            }
            'i' => {
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                let ago = time
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|d| git::ago(d.as_secs() as i64));
                self.say(format!("{}  {size} bytes  changed {}", path.display(), ago.unwrap_or_default()));
            }
            '?' => {
                let help = "l Enter  open a file or a folder\ns        open in a split side by side\nS        open in a split below\nt        open in a new tab\nh C      close the folder\nz        close all folders\na        new file, or a folder when it ends with /\nA        new folder\nr        rename\nd        move to the trash\ny x p    copy, cut, put\nc m      copy to, move to\nY        copy the path\no        open with the desktop\ni        size and time\nH        hide or show hidden files\n.        make this folder the root\nBackspace  go up a folder\nR        read again\n[c ]c    file with a git change\n\\ q      close the tree";
                self.float = Some(crate::editor::Float {
                    title: "File tree".into(),
                    lines: help.lines().map(|l| (l.to_string(), Style::fg(self.theme.text))).collect(),
                    markdown: false,
                    top: 0,
                });
            }
            _ => return false,
        }
        true
    }

    /// The next file with a git change in the tree.
    pub fn tree_change(&self, fwd: bool) -> Option<usize> {
        let at = self.cur().line;
        let has = |l: &usize| !self.tree.rows[*l].dir && self.tree.status.contains_key(&self.tree.rows[*l].path);
        let n = self.tree.rows.len();
        if fwd { (at + 1..n).find(has) } else { (0..at).rev().find(has) }
    }

    /// The git mark at the end of a row.
    pub fn tree_mark(&self, line: usize) -> Option<(char, crate::color::Rgb)> {
        let r = self.tree.rows.get(line).filter(|r| !r.dir)?;
        let th = &self.theme;
        Some(match self.tree.status.get(&r.path)? {
            '?' => ('?', th.gold),
            'A' => ('+', th.foam),
            'S' => ('✓', th.pine),
            'D' => ('-', th.love),
            'U' => ('!', th.love),
            'R' => ('→', th.iris),
            _ => ('~', th.rose),
        })
    }

    fn lead(&self, p: &Path) -> String {
        let s = p.strip_prefix(&self.tree.root).unwrap_or(p).display().to_string();
        if p.is_dir() && !s.is_empty() && p != self.tree.root { format!("{s}/") } else { s }
    }

    fn tree_done(&mut self, done: std::io::Result<()>, to: &Path) {
        if let Err(e) = done {
            self.error(e.to_string());
        }
        for up in to.ancestors().skip(1).take_while(|a| *a != self.tree.root) {
            self.tree.open.insert(up.to_path_buf());
        }
        self.fill_tree();
        self.tree_to(to);
        self.refresh_repo();
    }

    fn tree_move(&mut self, from: &Path, to: &Path) {
        if from == to {
            return;
        }
        if to.exists() {
            return self.error(format!("{} exists already", to.display()));
        }
        let done = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::rename(from, to));
        if done.is_ok() {
            // Open files follow to their new place.
            let ids: Vec<usize> = self
                .bufs
                .values()
                .filter(|b| b.is_file() && b.path.as_deref().is_some_and(|p| p.starts_with(from)))
                .map(|b| b.id)
                .collect();
            for id in ids {
                self.lsp_close(id);
                if let Some(b) = self.bufs.get_mut(&id)
                    && let Some(p) = b.path.clone()
                {
                    let rest = p.strip_prefix(from).unwrap_or(&p);
                    b.path = Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
                    b.kind = crate::syntax::detect(b.path.as_deref(), b.text.line(0));
                    b.syntax = None;
                }
                self.start_syntax(id);
                self.refresh_base(id);
                self.lsp_open(id);
            }
        }
        self.tree_done(done, to);
    }

    fn tree_copy(&mut self, from: &Path, to: &Path) {
        if to.exists() {
            return self.error(format!("{} exists already", to.display()));
        }
        fn copy(a: &Path, b: &Path) -> std::io::Result<()> {
            if !a.is_dir() {
                return std::fs::copy(a, b).map(drop);
            }
            // The list comes first, so a copy into the folder itself ends.
            let items = std::fs::read_dir(a)?.collect::<std::io::Result<Vec<_>>>()?;
            std::fs::create_dir_all(b)?;
            items.iter().try_for_each(|e| copy(&e.path(), &b.join(e.file_name())))
        }
        let done = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| copy(from, to));
        self.tree_done(done, to);
    }
}

/// Moves a path to the desktop's trash.
pub fn trash(p: &Path) -> Result<(), String> {
    let tools: &[&[&str]] =
        if cfg!(target_os = "macos") { &[&["trash"]] } else { &[&["gio", "trash"], &["trash-put"]] };
    for t in tools {
        let run = Command::new(t[0]).args(&t[1..]).arg(p).stdin(Stdio::null()).output();
        match run {
            Ok(o) if o.status.success() => return Ok(()),
            Ok(o) => return Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            Err(_) => {}
        }
    }
    Err("Nothing to move files to the trash with. Install glib2 (gio) or trash-cli".into())
}
