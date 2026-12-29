//! The command line: `:` commands, searches and small questions.

use std::path::{Path, PathBuf};

use soroi_desktop_theme::Palette;

use crate::buffer::{BufId, Buffer, Role};
use crate::editor::{Editor, Mode};
use crate::git;
use crate::key::{Code, Input, Key};
use crate::keymap::{Cmd, What as Does};
use crate::motion::line_start;
use crate::palette::{COMMANDS, Row, What};
use crate::register::Shape;
use crate::search::{self, Pattern};
use crate::text::{Pos, next_col, pos, prev_col, word_at};

type Then = Box<dyn FnOnce(&mut Editor, String)>;
type ThenKey = Box<dyn FnOnce(&mut Editor, char)>;
type Lines = (usize, usize);

pub struct CmdLine {
    /// `:`, `/`, `?`, `r` for a new name or `p` for a question.
    pub kind: char,
    pub label: String,
    pub text: String,
    pub at: usize,
    /// The whole text is selected.
    pub all: bool,
    /// The operator that waits for this search.
    pub op: Option<(Cmd, Option<char>)>,
    then: Option<Then>,
    /// The mode, the cursor and the top line before a search.
    from: (Mode, Pos, usize),
    old: (Option<Pattern>, bool),
    hist: usize,
    typed: String,
    /// The lines a command works on, from a selection or a count.
    pub lines: String,
    /// The rows of the palette, the chosen one and the first that shows.
    pub rows: Vec<Row>,
    pub row: usize,
    pub top: usize,
    wait: bool,
    pub preview: Option<Preview>,
}

/// `:s` as it is typed: the lines show what they would become.
pub struct Preview {
    pub buf: BufId,
    pub lines: (usize, usize),
    pub pat: Pattern,
    pub with: Option<String>,
    pub all: bool,
}

/// Keys and what they answer.
pub type Answers = &'static [(char, &'static str)];

/// Waits for one key.
pub struct Confirm {
    pub text: String,
    pub answers: Answers,
    /// The text the question is about.
    pub mark: Option<(Pos, Pos)>,
    then: ThenKey,
}

/// Short form, name and what it does.
pub const CMDS: &[(&str, &str, &str)] = &[
    ("w", "write", "Save the file"),
    ("wa", "wall", "Save all files"),
    ("up", "update", "Save the file when it changed"),
    ("q", "quit", "Close the window"),
    ("qa", "qall", "Quit"),
    ("wq", "wq", "Save and close the window"),
    ("x", "xit", "Save and close the window"),
    ("wqa", "wqall", "Save all files and quit"),
    ("xa", "xall", "Save all files and quit"),
    ("e", "edit", "Open a file, or read this one again with !"),
    ("ene", "enew", "New empty file"),
    ("f", "file", "Show the file name"),
    ("bd", "bdelete", "Close the file"),
    ("bn", "bnext", "Next file"),
    ("bp", "bprevious", "File before"),
    ("b", "buffer", "Go to an open file"),
    ("ls", "buffers", "Open files"),
    ("sp", "split", "Split the window"),
    ("vs", "vsplit", "Split the window side by side"),
    ("new", "new", "New file in a split"),
    ("vne", "vnew", "New file in a split side by side"),
    ("on", "only", "Close the other windows"),
    ("clo", "close", "Close the window"),
    ("tabe", "tabedit", "Open a file in a new tab"),
    ("tabnew", "tabnew", "New tab"),
    ("tabc", "tabclose", "Close the tab"),
    ("tabo", "tabonly", "Close the other tabs"),
    ("tabn", "tabnext", "Next tab"),
    ("tabp", "tabprevious", "Tab before"),
    ("s", "substitute", "Replace text: s/old/new/g"),
    ("g", "global", "Run a command on lines that match"),
    ("v", "vglobal", "Run a command on lines that do not match"),
    ("d", "delete", "Delete lines"),
    ("y", "yank", "Yank lines"),
    ("pu", "put", "Put a register on its own lines"),
    ("m", "move", "Move lines"),
    ("t", "copy", "Copy lines"),
    ("j", "join", "Join lines"),
    ("norm", "normal", "Type keys on each line"),
    ("sor", "sort", "Sort lines: ! turns it around, u drops doubles, n by number, i ignores case"),
    ("r", "read", "Put a file or the output of !command below"),
    ("ret", "retab", "Turn tabs into spaces, or back"),
    ("noh", "nohlsearch", "Clear search highlights"),
    ("se", "set", "Change an option for now"),
    ("setf", "setfiletype", "Set the file type"),
    ("reg", "registers", "Show registers"),
    ("marks", "marks", "Show marks"),
    ("ju", "jumps", "Show jumps"),
    ("changes", "changes", "Show places of changes"),
    ("u", "undo", "Undo"),
    ("red", "redo", "Redo"),
    ("cn", "cnext", "Next place in the list"),
    ("cp", "cprevious", "Place before in the list"),
    ("cope", "copen", "Open the list"),
    ("ccl", "cclose", "Close the list"),
    ("cd", "cd", "Change the folder"),
    ("pw", "pwd", "Show the folder"),
    ("mes", "messages", "Show earlier messages"),
    ("h", "help", "Show all keys and commands"),
    ("checkt", "checktime", "Read files again that changed on disk"),
    ("theme", "theme", "Change the colours for now"),
    ("Settings", "Settings", "Open the settings file"),
    ("Format", "Format", "Format the file"),
    ("LspInfo", "LspInfo", "Show the language servers"),
    ("LspRestart", "LspRestart", "Start the language servers again"),
    ("Neotree", "Neotree", "Open or close the file tree"),
    ("DiffviewOpen", "DiffviewOpen", "Diff of the work tree, or of a commit range"),
    ("DiffviewFileHistory", "DiffviewFileHistory", "Commits of the repository, or of a file with %"),
    ("DiffviewClose", "DiffviewClose", "Close the diff"),
    ("GitGraph", "GitGraph", "Git graph"),
    ("MarkdownPreview", "MarkdownPreview", "Show the Markdown file in the browser"),
    ("MarkdownPreviewStop", "MarkdownPreviewStop", "End the preview"),
    ("MarkdownPreviewToggle", "MarkdownPreviewToggle", "Start or end the preview"),
    ("ter", "terminal", "Open a shell in this window, or run a command in it"),
];

/// Commands that take a file name.
const FILES: [&str; 9] = ["edit", "write", "split", "vsplit", "tabedit", "tabnew", "read", "cd", "DiffviewFileHistory"];

impl Editor {
    pub fn start_command(&mut self, kind: char, text: &str) {
        let label = if kind == 'r' { "New name" } else { "" };
        self.cmdline = Some(CmdLine {
            kind,
            label: label.into(),
            text: text.into(),
            at: text.len(),
            all: false,
            op: None,
            then: None,
            from: (self.mode, self.cur(), self.win().top),
            old: (self.search.clone(), self.highlight),
            hist: 0,
            typed: String::new(),
            lines: String::new(),
            rows: Vec::new(),
            row: 0,
            top: 0,
            wait: false,
            preview: None,
        });
        self.mode = Mode::Command;
        self.message = None;
        self.float = None;
        self.command_changed();
    }

    /// Opens the palette for some lines.
    pub fn start_lines(&mut self, lines: String, label: &str) {
        self.start_command(':', "");
        if let Some(l) = &mut self.cmdline {
            (l.lines, l.label) = (lines, label.into());
        }
    }

    /// Asks for a text and runs `then` with it.
    pub fn prompt(&mut self, label: &str, text: &str, then: impl FnOnce(&mut Editor, String) + 'static) {
        self.start_command('p', text);
        if let Some(l) = &mut self.cmdline {
            l.label = label.into();
            l.then = Some(Box::new(then));
        }
    }

    /// Asks a question that one key answers.
    pub fn ask(&mut self, text: String, answers: Answers, then: impl FnOnce(&mut Editor, char) + 'static) {
        self.confirm = Some(Confirm { text, answers, mark: None, then: Box::new(then) });
        self.dirty = true;
    }

    pub fn confirm_key(&mut self, k: Key) {
        if let Some(c) = self.confirm.take() {
            self.message = None;
            (c.then)(self, k.char().unwrap_or('\0'));
        }
    }

    pub fn remember(&mut self, kind: char, s: &str) {
        if s.is_empty() {
            return;
        }
        self.regs.set(kind, s.into());
        if self.replaying > 0 {
            return;
        }
        let h = self.history.entry(kind).or_default();
        h.retain(|x| x != s);
        h.push(s.into());
        if h.len() > 200 {
            h.remove(0);
        }
    }

    pub fn command_input(&mut self, i: Input) {
        let Some(l) = &mut self.cmdline else {
            self.mode = Mode::Normal;
            return;
        };
        let k = match i {
            Input::Key(k) => k,
            Input::Text(t) => {
                let t = t.replace(['\n', '\r'], " ");
                if std::mem::take(&mut l.all) {
                    l.text.clear();
                    l.at = 0;
                }
                l.text.insert_str(l.at, &t);
                l.at += t.len();
                return self.command_changed();
            }
            Input::Erase(_) => return,
        };
        if std::mem::take(&mut l.wait) {
            let new = if k.is_ctrl('w') {
                let (s, p) = (self.line(), self.cur());
                word_at(s, p.col).map(|(a, b)| s[a..b].to_string())
            } else {
                k.char().and_then(|c| self.regs.get(Some(c))).map(|r| r.text.replace('\n', " "))
            };
            if let (Some(l), Some(t)) = (&mut self.cmdline, new) {
                l.text.insert_str(l.at, &t);
                l.at += t.len();
            }
            return self.command_changed();
        }
        if replace_all(&mut l.all, &mut l.text, &mut l.at, k) {
            return self.command_changed();
        }
        let kind = l.kind;
        match k {
            k if k.is_ctrl('a') => {
                (l.all, l.at) = (!l.text.is_empty(), l.text.len());
                return;
            }
            Key::ESC => return self.command_cancel(),
            k if k.is_ctrl('c') => return self.command_cancel(),
            Key { code: Code::Enter, .. } => return self.command_accept(),
            Key { code: Code::Tab, .. } if kind == ':' => return self.command_tab(),
            k if k.is_ctrl('n') || k.is_ctrl('j') || k.code == Code::Down => return self.command_step(true),
            k if k.is_ctrl('p') || k.is_ctrl('k') || matches!(k.code, Code::Up | Code::BackTab) => {
                return self.command_step(false);
            }
            k if k.is_ctrl('r') => {
                l.wait = true;
                return;
            }
            k if k.is_ctrl('y') => {}
            k if k.is_ctrl('b') || k.code == Code::Home => l.at = 0,
            k if k.is_ctrl('e') || k.code == Code::End => l.at = l.text.len(),
            k if k.code == Code::Left => l.at = prev_col(&l.text, l.at),
            k if k.code == Code::Right => l.at = next_col(&l.text, l.at),
            k if k.is_ctrl('w') || (k.code == Code::Backspace && (k.ctrl || k.alt)) => {
                let cut = l.text[..l.at].trim_end();
                let word = |c: char| c.is_alphanumeric() || c == '_';
                let same = cut.chars().next_back().is_some_and(word);
                let to = cut.trim_end_matches(|c: char| !c.is_whitespace() && word(c) == same).len();
                l.text.replace_range(to..l.at, "");
                l.at = to;
            }
            k if k.is_ctrl('u') => {
                l.text.replace_range(..l.at, "");
                l.at = 0;
            }
            k if k.code == Code::Backspace || k.is_ctrl('h') => {
                if l.text.is_empty() {
                    return self.command_cancel();
                }
                let to = prev_col(&l.text, l.at);
                l.text.replace_range(to..l.at, "");
                l.at = to;
            }
            k if k.code == Code::Delete => {
                let to = next_col(&l.text, l.at);
                l.text.replace_range(l.at..to, "");
            }
            k => {
                let Some(c) = k.char() else { return };
                l.text.insert(l.at, c);
                l.at += c.len_utf8();
            }
        }
        l.hist = 0;
        self.command_changed();
    }

    /// Shows what the typed text does so far.
    fn command_changed(&mut self) {
        let Some(l) = &mut self.cmdline else { return };
        (l.row, l.top) = (0, 0);
        let (kind, text, from) = (l.kind, l.text.clone(), l.from);
        let whole = format!("{}{text}", l.lines);
        if matches!(kind, '/' | '?') {
            let old = l.old.clone();
            self.set_cur(from.1);
            self.win_mut().top = from.2;
            let text = search::split_offset(&text, kind).0;
            match search::compile(text, true).ok().filter(|_| !text.is_empty()) {
                Some(p) => {
                    let hit = p.next(&self.buf().text, from.1, kind == '/');
                    (self.search, self.highlight) = (Some(p), true);
                    if let Some((a, _, _)) = hit {
                        self.set_cur(a);
                    }
                }
                None => (self.search, self.highlight) = old,
            }
        } else if kind == ':' {
            let p = self.preview_of(&whole);
            let fills = self.offers().unwrap_or_default();
            let rows = self.palette_rows(&text, fills);
            if let Some(l) = &mut self.cmdline {
                (l.preview, l.rows) = (p, rows);
            }
        }
    }

    fn preview_of(&mut self, text: &str) -> Option<Preview> {
        let (range, rest) = self.range(text).ok()?;
        let (name, _, args) = split_name(rest);
        if resolve(name)? != "substitute" || args.is_empty() {
            return None;
        }
        let (pat, with, flags) = split_sub(args)?;
        let pat = search::compile(&pat, true).ok()?;
        if pat.source.is_empty() {
            return None;
        }
        let here = self.cur().line + 1;
        let (a, b) = range.unwrap_or((here, here));
        Some(Preview { buf: self.buf_id(), lines: (a.max(1) - 1, b.max(1) - 1), pat, with, all: flags.contains('g') })
    }

    fn command_cancel(&mut self) {
        let Some(l) = self.cmdline.take() else { return };
        self.mode = l.from.0;
        if matches!(l.kind, '/' | '?') {
            (self.search, self.highlight) = l.old;
            self.set_cur(l.from.1);
            self.win_mut().top = l.from.2;
        }
        self.drop_capture();
    }

    fn command_accept(&mut self) {
        let Some(l) = self.cmdline.take() else { return };
        self.mode = l.from.0;
        match l.kind {
            ':' => match l.rows.get(l.row).map(|r| &r.what) {
                Some(What::Command(i)) if !l.lines.ends_with('!') => {
                    self.remember(':', COMMANDS[*i].0);
                    self.run_command(*i, &l.lines);
                }
                Some(What::Fill(s)) if s.ends_with('/') => {
                    let s = s.clone();
                    self.start_command(':', &s);
                }
                row => {
                    let text = if let Some(What::Fill(s)) = row { s } else { &l.text };
                    let line = format!("{}{text}", l.lines);
                    self.remember(':', &line);
                    self.command(&line);
                }
            },
            'r' => self.lsp_rename(&l.text),
            '/' | '?' => {
                let fwd = l.kind == '/';
                self.set_cur(l.from.1);
                self.win_mut().top = l.from.2;
                self.search_fwd = fwd;
                self.search = l.old.0;
                let (text, offset) = search::split_offset(&l.text, l.kind);
                if !l.text.is_empty() {
                    self.search_offset = offset;
                }
                if !text.is_empty() {
                    self.remember('/', text);
                    match search::compile(text, true) {
                        Ok(p) => self.search = Some(p),
                        Err(e) => {
                            self.drop_capture();
                            return self.error(format!("Bad pattern: {e}"));
                        }
                    }
                }
                match l.op {
                    Some((c, force)) => {
                        let Does::Op(op, target, _) = c.what else { return };
                        match self.op_span(op, target, force, c.count) {
                            Some(s) => self.apply(op, s, c.reg, 1, c.extra),
                            None => self.drop_capture(),
                        }
                    }
                    None => self.do_move(crate::keymap::Move::Typed(fwd), None),
                }
            }
            _ => {
                // An empty comment for the agent deletes it.
                if let Some(f) = l.then
                    && (!l.text.is_empty() || l.kind == 'c')
                {
                    f(self, l.text);
                } else {
                    self.drop_capture();
                }
            }
        }
    }

    fn command_history(&mut self, older: bool) {
        let Some(l) = &mut self.cmdline else { return };
        let kind = if l.kind == '?' { '/' } else { l.kind };
        let Some(h) = self.history.get(&kind) else { return };
        if l.hist == 0 {
            l.typed = l.text.clone();
        }
        // Only lines that start with what was typed.
        let fit: Vec<&String> = h.iter().rev().filter(|x| x.starts_with(&l.typed)).collect();
        let to = if older { l.hist + 1 } else { l.hist.saturating_sub(1) };
        if to > fit.len() {
            return;
        }
        let hist = to;
        l.text = if to == 0 { l.typed.clone() } else { fit[to - 1].clone() };
        l.at = l.text.len();
        self.command_changed();
        if let Some(l) = &mut self.cmdline {
            l.hist = hist;
        }
    }

    /// Up and Down walk through the rows. Without rows, or before the first one, they give older lines.
    fn command_step(&mut self, down: bool) {
        let Some(l) = &mut self.cmdline else { return };
        let n = l.rows.len();
        if n == 0 || l.hist > 0 || (!down && l.row == 0 && l.text.is_empty()) {
            return self.command_history(!down);
        }
        l.row = (l.row + if down { 1 } else { n - 1 }) % n;
    }

    /// Puts the chosen ending into the text, or goes to the next row.
    fn command_tab(&mut self) {
        let Some(l) = &mut self.cmdline else { return };
        let fill = |r: &Row| if let What::Fill(s) = &r.what { Some(s.clone()) } else { None };
        match l.rows.get(l.row).and_then(fill).or_else(|| l.rows.iter().find_map(fill)) {
            Some(s) => {
                (l.at, l.text) = (s.len(), s);
                self.command_changed();
            }
            None => self.command_step(true),
        }
    }

    /// The whole texts that finish the word at the cursor.
    fn offers(&self) -> Option<Vec<String>> {
        let l = self.cmdline.as_ref()?;
        let s = &l.text[..l.at];
        let from = s.len() - s.trim_start_matches(|c: char| !c.is_alphabetic()).len();
        let (name, _, args) = split_name(&s[from..]);
        s[from..].find(' ')?;
        let word = args.rsplit(' ').next().unwrap_or("");
        let head = &s[..l.at - word.len()];
        let whole = |v: Vec<String>| Some(v.into_iter().filter(|x| x != word).map(|x| format!("{head}{x}")).collect());
        let fit = |v: Vec<String>| whole(v.into_iter().filter(|x| x.starts_with(word)).collect());
        match resolve(name)? {
            "theme" => fit(Palette::ALL.iter().map(|p| p.key().to_string()).collect()),
            "set" => fit([
                "wrap",
                "nowrap",
                "relativenumber",
                "norelativenumber",
                "hlsearch",
                "nohlsearch",
                "shiftwidth=",
                "expandtab",
                "noexpandtab",
                "filetype=",
                "scrolloff=",
            ]
            .map(String::from)
            .into()),
            "setfiletype" => fit(crate::syntax::KINDS.iter().map(|k| k.name.to_string()).collect()),
            "buffer" | "bdelete" => {
                let names = self
                    .bufs
                    .values()
                    .filter(|b| b.is_file())
                    .filter_map(|b| b.path.as_deref())
                    .map(|p| self.short_path(p));
                whole(names.filter(|n| n.contains(word)).collect())
            }
            n if FILES.contains(&n) => whole(self.path_offers(word, n == "cd")),
            _ => None,
        }
    }

    fn path_offers(&self, word: &str, only_dirs: bool) -> Vec<String> {
        let (dir, start) = word.rsplit_once('/').map_or(("", word), |(d, s)| (if d.is_empty() { "/" } else { d }, s));
        let full = if dir.is_empty() { self.cwd.clone() } else { self.full_path(Path::new(dir)) };
        let lead = &word[..word.len() - start.len()];
        let Ok(rd) = std::fs::read_dir(full) else { return vec![] };
        let mut v: Vec<String> = rd
            .flatten()
            .filter_map(|e| {
                let is_dir = e.path().is_dir();
                let name = e.file_name().into_string().ok()?;
                let ok = name.starts_with(start)
                    && (!name.starts_with('.') || start.starts_with('.'))
                    && (is_dir || !only_dirs);
                ok.then(|| format!("{lead}{name}{}", if is_dir { "/" } else { "" }))
            })
            .collect();
        v.sort();
        v
    }

    // ---- running

    pub fn command(&mut self, text: &str) {
        match crate::palette::find(text) {
            Some(i) => self.run_command(i, ""),
            None => self.vim_command(text),
        }
    }

    pub fn vim_command(&mut self, text: &str) {
        let cur = self.cur();
        self.buf_mut().undo.begin(cur);
        if let Err(e) = self.run_line(text) {
            self.error(e);
        }
    }

    fn run_line(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim_start_matches([' ', ':']);
        let text = text.strip_prefix("silent! ").or(text.strip_prefix("silent ")).unwrap_or(text);
        if text.is_empty() || text.starts_with('"') {
            return Ok(());
        }
        let (range, rest) = self.range(text)?;
        let (name, bang, args) = split_name(rest);
        if name.is_empty() && rest.is_empty() {
            if let Some((_, b)) = range {
                let line = (b.max(1) - 1).min(self.buf().text.last());
                let q = self.keep_column(line, false);
                self.push_jump();
                self.win_mut().cur = q;
                self.scroll_to_cursor();
            }
            return Ok(());
        }
        // These take the rest of the line, also with a bar in it.
        let whole = matches!(name, "g" | "global" | "v" | "vglobal" | "norm" | "normal" | "!") || args.starts_with('!');
        let (args, next) = if whole { (args, None) } else { split_bar(args) };
        self.run_one(range, name, bang, args.trim_start())?;
        match next {
            Some(n) => self.run_line(n),
            None => Ok(()),
        }
    }

    /// Reads the lines a command works on, counted from 1.
    fn range<'a>(&mut self, s: &'a str) -> Result<(Option<Lines>, &'a str), String> {
        if let Some(r) = s.strip_prefix('%') {
            return Ok((Some((1, self.buf().text.len())), r));
        }
        let mut here = self.cur().line + 1;
        let (first, mut rest) = self.address(s, here)?;
        let mut a = first;
        let mut b = None;
        while rest.starts_with([',', ';']) {
            a = b.or(a).or(Some(here));
            if rest.starts_with(';') {
                here = a.unwrap_or(here);
            }
            let (x, r) = self.address(&rest[1..], here)?;
            (b, rest) = (Some(x.unwrap_or(here)), r);
        }
        let Some(a) = a else { return Ok((None, rest)) };
        let b = b.unwrap_or(a);
        let (a, b) = (a.min(b), a.max(b));
        if b > self.buf().text.len() {
            return Err("That line does not exist".into());
        }
        Ok((Some((a, b)), rest))
    }

    fn address<'a>(&mut self, s: &'a str, here: usize) -> Result<(Option<usize>, &'a str), String> {
        let mut s = s.trim_start();
        let t = &self.buf().text;
        let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let mut at: Option<usize> = None;
        let first = s.chars().next().unwrap_or(' ');
        match first {
            '0'..='9' => {
                let n = digits(s);
                at = s[..n].parse().ok();
                s = &s[n..];
            }
            '.' => (at, s) = (Some(here), &s[1..]),
            '$' => (at, s) = (Some(t.len()), &s[1..]),
            '\'' => {
                let c = s[1..].chars().next().ok_or("Which mark?")?;
                let v = self.buf().last_visual;
                let p = match c {
                    '<' => v.map(|v| v.0.min(v.1)),
                    '>' => v.map(|v| v.0.max(v.1)),
                    c => self.buf().marks.get(&c).copied(),
                };
                at = Some(p.ok_or(format!("Mark {c} is not set"))?.line.min(t.last()) + 1);
                s = &s[1 + c.len_utf8()..];
            }
            '/' | '?' => {
                let end = find_free(&s[1..], first).map_or(s.len(), |i| i + 1);
                let pat = search::compile(&s[1..end], true).map_err(|e| format!("Bad pattern: {e}"))?;
                let from = pos(here - 1, if first == '/' { t.line(here - 1).len() } else { 0 });
                let hit = pat.next(t, from, first == '/').ok_or(format!("Not found: {}", pat.source))?;
                at = Some(hit.0.line + 1);
                s = s.get(end + 1..).unwrap_or("");
            }
            _ => {}
        }
        loop {
            let r = s.trim_start();
            let Some(sign) = r.chars().next().filter(|c| matches!(c, '+' | '-')) else { break };
            let n = digits(&r[1..]);
            let by: usize = if n == 0 { 1 } else { r[1..1 + n].parse().unwrap_or(1) };
            let base = at.unwrap_or(here);
            at = Some(if sign == '+' { base + by } else { base.saturating_sub(by) });
            s = &r[1 + n..];
        }
        Ok((at, s))
    }

    fn run_one(&mut self, range: Option<(usize, usize)>, name: &str, bang: bool, args: &str) -> Result<(), String> {
        let cur = self.cur();
        let id = self.buf_id();
        let last = self.buf().text.last();
        let here = (cur.line, cur.line);
        // The lines, counted from 0.
        let (a, b) = range.map_or(here, |(a, b)| (a.max(1) - 1, (b.max(1) - 1).min(last)));
        let changes = |ed: &mut Editor| if ed.editable() { Ok(()) } else { Err("This text is read-only".to_string()) };
        let Some(full) = resolve(name) else {
            return Err(format!("There is no command {name}"));
        };
        match full {
            "write" | "update" => {
                if full == "update" && !self.buf().modified() {
                    return Ok(());
                }
                if !args.is_empty() {
                    let path = self.full_path(Path::new(args));
                    if path.exists() && !bang && self.buf().path.as_deref() != Some(&path) {
                        return Err(format!("{} exists already. Give another name", self.short_path(&path)));
                    }
                    self.save_as(id, path, range.map(|_| (a, b)));
                } else {
                    self.save_here(bang);
                }
            }
            "wall" => drop(self.save_all()),
            "quit" => self.quit_window(),
            "close" => {
                let w = self.win_id();
                self.close_window(w);
            }
            "wq" | "xit" => {
                if (full == "wq" || self.buf().modified()) && !self.save_now(id, bang) {
                    return Ok(());
                }
                self.quit_window();
            }
            "wqall" | "xall" => {
                self.save_all();
                self.quit = true;
            }
            "qall" => self.quit = true,
            "edit" if args.is_empty() => {
                if self.buf().modified() && !bang {
                    return Err("The file has unsaved changes. Reload the file from disk drops them".into());
                }
                self.reload(id);
            }
            "edit" => {
                let (path, line) = split_line(args);
                if self.open(Path::new(path))
                    && let Some(l) = line
                {
                    let b = self.buf_id();
                    self.go(b, pos(l, 0));
                }
            }
            "enew" => {
                self.focus_file_window();
                let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                self.show(b);
            }
            "file" => self.act(crate::keymap::Act::FileInfo, None, None),
            "bdelete" => {
                let b = if args.is_empty() { id } else { self.buffer_named(args)? };
                self.close_file(b, bang);
            }
            "bnext" | "bprevious" => {
                self.focus_file_window();
                if let Some(b) = self.next_file(self.buf_id(), full == "bnext") {
                    self.show(b);
                }
            }
            "buffer" if args.is_empty() => {}
            "buffer" => {
                let b = self.buffer_named(args)?;
                self.focus_file_window();
                self.show(b);
            }
            "buffers" => self.pick("buffers"),
            "split" | "vsplit" | "new" | "vnew" => {
                self.focus_file_window();
                self.split(full.starts_with('v'));
                if full.ends_with("new") {
                    let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                    self.show(b);
                } else if !args.is_empty() {
                    self.open(Path::new(args));
                }
            }
            "only" => self.window_key('o', None),
            "tabedit" | "tabnew" => {
                let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                self.new_tab(b);
                if !args.is_empty() {
                    self.open(Path::new(args));
                }
            }
            "tabclose" => self.close_tab(self.tab),
            "tabonly" => {
                for i in (0..self.tabs.len()).rev().filter(|i| *i != self.tab).collect::<Vec<_>>() {
                    self.close_tab(i);
                }
            }
            "tabnext" => match args.parse::<usize>() {
                Ok(n) => self.go_tab(n.max(1) - 1),
                Err(_) => self.go_tab((self.tab + 1) % self.tabs.len()),
            },
            "tabprevious" => self.go_tab((self.tab + self.tabs.len() - 1) % self.tabs.len()),
            "substitute" => {
                changes(self)?;
                self.substitute(a, b, args)?;
            }
            "global" | "vglobal" => {
                let not = bang || full == "vglobal";
                let (a, b) = if range.is_some() { (a, b) } else { (0, last) };
                self.global(a, b, args, not)?;
            }
            "delete" | "yank" => {
                let (reg, count) = reg_count(args);
                let b = count.map_or(b, |n| (b + n - 1).min(last));
                let a = if count.is_some() { b + 1 - count.unwrap_or(1).min(b + 1) } else { a };
                let span = crate::ops::Span::lines(a, b);
                if full == "yank" {
                    let r = self.reg_of(span);
                    self.regs.yank(reg, r);
                } else {
                    changes(self)?;
                    self.buf_mut().undo.cursor(pos(a, cur.col));
                    self.delete(span, reg);
                    let q = line_start(&self.buf().text, self.cur().line);
                    self.set_cur(q);
                }
            }
            "put" => {
                changes(self)?;
                let mut r = self.regs.get(args.chars().next()).ok_or("Nothing to put")?;
                r.shape = Shape::Lines;
                self.set_cur(pos(b, 0));
                self.put_reg(r, 1, bang || range == Some((0, 0)), false, false);
            }
            "move" | "copy" => {
                changes(self)?;
                let (to, _) = self.address(args, cur.line + 1)?;
                let to = to.ok_or("Which line?")?.min(last + 1);
                let lines = self.buf().text.lines[a..=b].to_vec();
                let n = lines.len();
                if full == "move" && to > a && to <= b {
                    return if to == b + 1 || to == a {
                        Ok(())
                    } else {
                        Err("Cannot move lines into themselves".into())
                    };
                }
                self.put_lines(to, &lines);
                let mut end = to + n - 1;
                if full == "move" {
                    let (x, y) = if to <= a { (a + n, b + n) } else { (a, b) };
                    self.delete_lines(x, y);
                    if to > a {
                        end -= n;
                    }
                }
                self.win_mut().cur = self.keep_column(end, false);
            }
            "join" => {
                changes(self)?;
                let b = if range.is_none_or(|r| r.0 == r.1) {
                    a + args.parse::<usize>().unwrap_or(2).max(2) - 1
                } else {
                    b
                };
                self.join(a, b, !bang);
                let q = line_start(&self.buf().text, a);
                self.set_cur(q);
            }
            "normal" => {
                let keys: Vec<Input> = args.chars().map(raw_key).map(Input::Key).collect();
                let lines: Vec<usize> = if range.is_some() { (a..=b).collect() } else { vec![cur.line] };
                self.each_line(lines, |ed, _| {
                    if range.is_some() {
                        ed.set_cur(pos(ed.cur().line, 0));
                    }
                    ed.feed(&keys);
                    ed.back_to_normal();
                    Ok(())
                })?;
            }
            "sort" => {
                changes(self)?;
                let (a, b) = if range.is_some() { (a, b) } else { (0, last) };
                self.sort(a, b, args, bang);
            }
            "read" => {
                changes(self)?;
                let text = match args.strip_prefix('!') {
                    Some(c) => shell(c, None, &self.cwd)?,
                    None => std::fs::read_to_string(self.full_path(Path::new(args))).map_err(|e| e.to_string())?,
                };
                let lines = git::to_lines(&text);
                let at = if range == Some((0, 0)) { 0 } else { b + 1 };
                self.put_lines(at, &lines);
                self.set_cur(pos(at.min(self.buf().text.last()), 0));
            }
            "!" => {
                if range.is_some() {
                    changes(self)?;
                    let input = self.buf().text.lines[a..=b].join("\n") + "\n";
                    let out = git::to_lines(&shell(args, Some(&input), &self.cwd)?);
                    self.set_lines(a, b, &out);
                    let q = line_start(&self.buf().text, a);
                    self.set_cur(q);
                } else {
                    let (args, cwd) = (args.to_string(), self.cwd.clone());
                    self.spawn(move || {
                        let out = shell(&args, None, &cwd);
                        Box::new(move |ed| {
                            match out {
                                Ok(o) if o.trim().lines().count() > 1 => ed.show_text(&format!("!{args}"), &o),
                                Ok(o) => ed.say(o.trim().to_string()),
                                Err(e) => ed.error(e),
                            }
                            ed.check_disk();
                        })
                    });
                }
            }
            ">" | "<" => {
                changes(self)?;
                let n = 1 + args.chars().filter(|c| *c == name.chars().next().unwrap_or('>')).count();
                self.shift(a, b, full == ">", n);
                let q = line_start(&self.buf().text, b);
                self.set_cur(q);
            }
            "&" => {
                changes(self)?;
                self.substitute(a, b, "")?;
            }
            "retab" => {
                changes(self)?;
                for l in 0..=last {
                    let c = self.indent_cols(l);
                    self.set_indent(l, c);
                }
            }
            "nohlsearch" => self.highlight = false,
            "set" => {
                for o in args.split_whitespace() {
                    self.set_option(o)?;
                }
            }
            "setfiletype" => self.set_kind(args),
            "registers" => {
                let rows: Vec<String> = self
                    .regs
                    .list()
                    .into_iter()
                    .map(|(c, r)| format!("\"{c}   {}", r.text.replace('\n', "⏎")))
                    .collect();
                self.show_text("Registers", &rows.join("\n"));
            }
            "marks" => {
                let mut v: Vec<(char, Pos)> = self.buf().marks.iter().map(|(c, p)| (*c, *p)).collect();
                v.sort();
                let t = &self.buf().text;
                let rows: Vec<String> = v
                    .iter()
                    .map(|(c, p)| format!("{c} {:>6}:{:<4} {}", p.line + 1, p.col + 1, t.line(p.line).trim()))
                    .collect();
                self.show_text("Marks", &rows.join("\n"));
            }
            "jumps" | "changes" => {
                let v = if full == "jumps" {
                    self.win().jumps.iter().rev().filter(|j| self.bufs.contains_key(&j.0)).copied().collect()
                } else {
                    self.buf().changes.iter().rev().map(|p| (id, *p)).collect::<Vec<_>>()
                };
                let items = v.into_iter().filter_map(|(b, p)| {
                    let b = &self.bufs[&b];
                    Some(crate::editor::ListItem {
                        path: b.path.clone()?,
                        at: p,
                        text: b.text.line(p.line).trim().into(),
                        severity: 0,
                    })
                });
                let items = items.collect();
                self.show_list(if full == "jumps" { "Jumps" } else { "Changes" }, items);
            }
            "undo" => self.act(crate::keymap::Act::Undo, None, None),
            "redo" => self.act(crate::keymap::Act::Redo, None, None),
            "cnext" => self.list_step(1),
            "cprevious" => self.list_step(-1),
            "copen" => {
                let items = std::mem::take(&mut self.list);
                self.show_list("List", items);
            }
            "cclose" => self.close_list(),
            "cd" => {
                let dir = self.full_path(Path::new(if args.is_empty() { "~" } else { args }));
                std::env::set_current_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                self.cwd = dir;
                self.refresh_repo();
                self.tree_root();
            }
            "pwd" => self.say(crate::settings::tilde(&self.cwd)),
            "messages" => {
                let rows: Vec<&str> = self.messages.iter().map(|m| m.0.as_str()).collect();
                let rows = rows.join("\n");
                self.show_text("Messages", &rows);
            }
            "help" => {
                let text = help();
                self.show_text("Help", &text);
                self.window_even();
            }
            "checktime" => self.check_disk(),
            "theme" => {
                let p = Palette::ALL.into_iter().find(|p| p.key() == args);
                self.theme = crate::color::Theme::of(p.ok_or(format!("There is no theme {args}"))?);
            }
            "Settings" => {
                let f = crate::settings::config_file();
                if !f.exists() {
                    crate::buffer::write_file(&f, crate::settings::SAMPLE.as_bytes()).map_err(|e| e.to_string())?;
                }
                self.open(&f);
            }
            "Format" => self.format(id, false),
            "LspInfo" => self.lsp_info(),
            "LspRestart" => self.lsp_restart(),
            "Neotree" => self.toggle_tree(),
            "DiffviewOpen" => self.open_diff(args),
            "DiffviewFileHistory" => {
                let path = match args {
                    "" => None,
                    "%" => self.buf().path.clone(),
                    p => Some(self.full_path(Path::new(p))),
                };
                self.open_history(path, range.map(|_| (a, b + 1)));
            }
            "DiffviewClose" => {
                if self.diff().is_some() {
                    self.close_tab(self.tab);
                }
            }
            "GitGraph" => self.open_graph(),
            "MarkdownPreview" => self.open_preview(),
            "MarkdownPreviewStop" => self.stop_preview(),
            "MarkdownPreviewToggle" => self.toggle_preview(),
            "terminal" => self.open_terminal((!args.is_empty()).then(|| args.to_string()), false),
            _ => {}
        }
        Ok(())
    }

    /// Ends whatever mode a played key sequence left open.
    fn back_to_normal(&mut self) {
        for _ in 0..3 {
            if self.mode != Mode::Normal || !self.pending.is_empty() {
                self.input(Input::Key(Key::ESC));
            }
        }
    }

    /// Runs something on lines while it changes how many there are.
    fn each_line(
        &mut self,
        lines: Vec<usize>,
        mut f: impl FnMut(&mut Editor, usize) -> Result<(), String>,
    ) -> Result<(), String> {
        let id = self.buf_id();
        let mut by = 0isize;
        self.replaying += 1;
        let mut done = Ok(());
        for l in lines {
            let l = l.saturating_add_signed(by);
            let n = self.buf().text.len();
            if l >= n {
                break;
            }
            self.win_mut().cur = pos(l, 0);
            self.buf_mut().undo.cursor(pos(l, 0));
            done = f(self, l);
            if done.is_err() || self.buf_id() != id {
                break;
            }
            by += self.buf().text.len() as isize - n as isize;
        }
        self.replaying -= 1;
        done
    }

    fn global(&mut self, a: usize, b: usize, args: &str, not: bool) -> Result<(), String> {
        let d = args.chars().next().filter(|c| !c.is_alphanumeric()).ok_or("Use :g/pattern/command")?;
        let rest = &args[d.len_utf8()..];
        let end = find_free(rest, d).unwrap_or(rest.len());
        let pat = self.pattern(&rest[..end])?;
        let cmd = rest.get(end + d.len_utf8()..).unwrap_or("").trim().to_string();
        let t = &self.buf().text;
        let lines: Vec<usize> = (a..=b).filter(|l| pat.in_line(t.line(*l)).is_empty() == not).collect();
        if lines.is_empty() {
            return Err(format!("Not found: {}", pat.source));
        }
        (self.search, self.highlight) = (Some(pat), true);
        if cmd.is_empty() || cmd == "p" {
            let path = self.buf().path.clone().unwrap_or_default();
            let items = lines
                .iter()
                .map(|l| crate::editor::ListItem {
                    path: path.clone(),
                    at: pos(*l, 0),
                    text: self.buf().text.line(*l).trim().into(),
                    severity: 0,
                })
                .collect();
            self.show_list("Lines", items);
            return Ok(());
        }
        if matches!(cmd.as_str(), "d" | "delete") {
            if !self.editable() {
                return Ok(());
            }
            let drop: std::collections::HashSet<usize> = lines.iter().copied().collect();
            let keep: Vec<String> =
                (a..=b).filter(|l| !drop.contains(l)).map(|l| self.buf().text.line(l).to_string()).collect();
            let gone = lines.len();
            self.buf_mut().undo.cursor(pos(lines[0], 0));
            self.set_lines(a, b, &keep);
            let at = lines[gone - 1] + 1 - gone;
            self.set_cur(line_start(&self.buf().text, at));
            self.say(format!("{gone} fewer lines"));
            return Ok(());
        }
        self.each_line(lines, |ed, _| ed.run_line(&cmd))
    }

    /// Compiles a pattern. An empty one is the last search.
    fn pattern(&self, p: &str) -> Result<Pattern, String> {
        if p.is_empty() {
            return self.search.clone().ok_or("No search yet".into());
        }
        search::compile(p, true).map_err(|e| format!("Bad pattern: {e}"))
    }

    fn substitute(&mut self, a: usize, b: usize, args: &str) -> Result<(), String> {
        let (pat, with, flags) = match split_sub(args) {
            Some((p, w, f)) => (p, w.unwrap_or_default(), f),
            None => {
                let (p, w, _) = self.last_sub.clone().ok_or("No substitution yet")?;
                (p, w, args.trim_start_matches('&').to_string())
            }
        };
        let known = flags.trim_start_matches(|c| "&cegiInp#lr".contains(c));
        let (a, b) = match known.trim() {
            "" => (a, b),
            n => {
                let n: usize = n.parse().map_err(|_| format!("Unknown flags {known}"))?;
                (b, (b + n.max(1) - 1).min(self.buf().text.last()))
            }
        };
        let source = match flags.chars().find(|c| matches!(c, 'i' | 'I')) {
            Some('i') => format!("{pat}\\c"),
            Some(_) => format!("{pat}\\C"),
            None => pat.clone(),
        };
        let p = self.pattern(&source)?;
        let with = if with == "~" { self.last_sub.as_ref().map(|l| l.1.clone()).unwrap_or_default() } else { with };
        self.last_sub = Some((p.source.clone(), with.clone(), flags.clone()));
        self.remember('/', &p.source.clone());
        (self.search, self.highlight) = (Some(p.clone()), true);
        let all = flags.contains('g');
        if flags.contains('n') {
            let n = p.all(&self.buf().text, a, b + 1).len();
            self.set_cur(line_start(&self.buf().text, self.cur().line));
            self.say(format!("{n} matches"));
            return Ok(());
        }
        if flags.contains('c') {
            self.sub_ask(Sub { pat: p, with, all, end: b, at: pos(a, 0), count: 0 });
            return Ok(());
        }
        if p.is_multi() {
            let text = self.buf().text.lines[a..=b].join("\n") + "\n";
            let Some((new, parts)) = p.replace(&text, &with, true) else {
                return Err(format!("Not found: {}", p.source));
            };
            self.set_lines(a, b, &git::to_lines(&new));
            let upto = new[..parts[parts.len() - 1].0].matches('\n').count();
            self.set_cur(line_start(&self.buf().text, (a + upto).min(self.buf().text.last())));
            self.say_count(parts.len(), 0);
            return Ok(());
        }
        let t = &self.buf().text;
        let mut new: Vec<(usize, String)> = Vec::new();
        let mut count = 0;
        let mut more = 0;
        for l in a..=b {
            if let Some((s, parts)) = p.replace(t.line(l), &with, all) {
                count += parts.len();
                more += s.matches('\n').count();
                new.push((l, s));
            }
        }
        let (Some(first), Some(last)) = (new.first().map(|n| n.0), new.last().map(|n| n.0)) else {
            return if flags.contains('e') { Ok(()) } else { Err(format!("Not found: {}", p.source)) };
        };
        let n = new.len();
        self.buf_mut().undo.cursor(pos(first, 0));
        if n > 200 {
            // One edit for all lines. An edit per line would be slow in a long file.
            let mut it = new.into_iter().peekable();
            let mut out: Vec<String> = Vec::new();
            for l in first..=last {
                match it.next_if(|x| x.0 == l) {
                    Some((_, s)) => out.extend(s.split('\n').map(String::from)),
                    None => out.push(self.buf().text.line(l).to_string()),
                }
            }
            self.set_lines(first, last, &out);
        } else {
            let id = self.buf_id();
            for (l, s) in new.into_iter().rev() {
                let len = self.buf().text.line(l).len();
                self.edit(id, pos(l, 0), pos(l, len), &s);
            }
        }
        self.set_cur(line_start(&self.buf().text, last + more));
        self.say_count(count, n);
        Ok(())
    }

    fn say_count(&mut self, n: usize, lines: usize) {
        if n > 2 {
            let on = if lines > 0 {
                format!(" on {lines} line{}", if lines == 1 { "" } else { "s" })
            } else {
                String::new()
            };
            self.say(format!("{n} substitutions{on}"));
        }
    }

    /// Shows the next match of `:s///c` and asks.
    fn sub_ask(&mut self, s: Sub) {
        let Some((a, b, new)) = self.sub_find(&s) else {
            if s.count == 0 {
                self.error(format!("Not found: {}", s.pat.source));
            } else {
                self.say_count(s.count, 0);
            }
            return;
        };
        self.set_cur(a);
        self.center();
        let shown = new.replace('\n', "⏎");
        self.confirm = Some(Confirm {
            text: format!("Replace with \"{shown}\"?"),
            answers: &[('y', "Yes"), ('n', "No"), ('a', "All"), ('l', "Last"), ('q', "Stop")],
            mark: Some((a, b)),
            then: Box::new(move |ed, c| {
                let mut s = s;
                match c {
                    'y' | 'l' | 'a' => {
                        ed.sub_apply(&mut s, a, b, &new);
                        if c == 'a' {
                            while let Some((a, b, new)) = ed.sub_find(&s) {
                                ed.sub_apply(&mut s, a, b, &new);
                            }
                        }
                        if c == 'y' {
                            ed.sub_ask(s);
                        } else {
                            ed.say_count(s.count, 0);
                        }
                    }
                    'n' => {
                        s.at = if s.all { b.max(pos(a.line, a.col + 1)) } else { pos(a.line + 1, 0) };
                        if ed.sub_find(&s).is_some() {
                            ed.sub_ask(s);
                        }
                    }
                    _ => {}
                }
            }),
        });
    }

    fn sub_apply(&mut self, s: &mut Sub, a: Pos, b: Pos, new: &str) {
        let id = self.buf_id();
        let n = self.buf().text.len();
        let e = self.edit(id, a, b, new);
        let more = self.buf().text.len() as isize - n as isize;
        s.end = s.end.saturating_add_signed(more);
        s.count += 1;
        let next = if a == b { pos(e.line, next_col(self.buf().text.line(e.line), e.col)) } else { e };
        s.at = if s.all && (a != b || next != e) { next } else { pos(e.line + 1, 0) };
        self.set_cur(line_start(&self.buf().text, e.line));
    }

    fn sub_find(&self, s: &Sub) -> Option<(Pos, Pos, String)> {
        let t = &self.buf().text;
        for l in s.at.line..=s.end.min(t.last()) {
            let from = if l == s.at.line { s.at.col } else { 0 };
            let hits = s.pat.in_line(t.line(l));
            if let Some(i) = hits.iter().position(|h| h.0 >= from) {
                let (out, parts) = s.pat.replace(t.line(l), &s.with, true)?;
                let (x, y) = parts[i];
                return Some((pos(l, hits[i].0), pos(l, hits[i].1), out[x..y].to_string()));
            }
        }
        None
    }

    fn sort(&mut self, a: usize, b: usize, flags: &str, reverse: bool) {
        let mut v = self.buf().text.lines[a..=b].to_vec();
        let fold = flags.contains('i');
        let key = |s: &String| if fold { s.to_lowercase() } else { s.clone() };
        if flags.contains('n') {
            let num = |s: &String| {
                let at = s.find(|c: char| c.is_ascii_digit())?;
                let minus = s[..at].ends_with('-');
                let n: String = s[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
                n.parse::<i64>().ok().map(|n| if minus { -n } else { n })
            };
            v.sort_by_key(num);
        } else {
            v.sort_by_cached_key(key);
        }
        if flags.contains('u') {
            v.dedup_by_key(|s| key(s));
        }
        if reverse {
            v.reverse();
        }
        self.set_lines(a, b, &v);
        self.set_cur(line_start(&self.buf().text, a));
    }

    /// Replaces the lines `a..=b`.
    pub fn set_lines(&mut self, a: usize, b: usize, new: &[String]) {
        let id = self.buf_id();
        if let Some(buf) = self.bufs.get_mut(&id) {
            let e = buf.replace_lines(a, b + 1, new);
            self.moved(id, &e);
        }
    }

    /// Puts lines before the line `at`.
    fn put_lines(&mut self, at: usize, new: &[String]) {
        let id = self.buf_id();
        if !new.is_empty()
            && let Some(buf) = self.bufs.get_mut(&id)
        {
            let e = buf.replace_lines(at, at, new);
            self.moved(id, &e);
        }
    }

    fn set_option(&mut self, o: &str) -> Result<(), String> {
        let (name, value) = o.split_once('=').map_or((o, None), |(a, b)| (a, Some(b)));
        let toggle = name.ends_with('!');
        let name = name.trim_end_matches('!');
        let (name, on) = match name.strip_prefix("no") {
            Some(n) if !matches!(name, "nohlsearch") || n == "hlsearch" => (n, false),
            _ => (name, true),
        };
        let number = || value.and_then(|v| v.parse::<usize>().ok()).ok_or(format!("{name} needs a number"));
        let flip = |now: bool| if toggle { !now } else { on };
        match name {
            "wrap" => {
                let to = flip(self.win().wrap);
                self.win_mut().wrap = to;
                self.settings.wrap = to;
            }
            "relativenumber" | "rnu" => self.settings.relative_numbers = flip(self.settings.relative_numbers),
            "number" | "nu" => {}
            "hlsearch" | "hls" => self.highlight = flip(self.highlight),
            "scrolloff" | "so" => self.settings.scroll_off = number()?,
            "shiftwidth" | "sw" | "tabstop" | "ts" | "softtabstop" | "sts" => {
                let n = number()?.clamp(1, 16);
                self.buf_mut().width = n;
            }
            "expandtab" | "et" => {
                let to = flip(!self.buf().tabs);
                self.buf_mut().tabs = !to;
            }
            "readonly" | "ro" => {
                let to = flip(self.buf().readonly);
                self.buf_mut().readonly = to;
            }
            "fileformat" | "ff" => self.buf_mut().crlf = value == Some("dos"),
            "filetype" | "ft" => match value {
                Some(v) => self.set_kind(v),
                None => self.say(self.buf().kind.name),
            },
            _ => return Err(format!("There is no option {name}")),
        }
        Ok(())
    }

    fn set_kind(&mut self, name: &str) {
        let id = self.buf_id();
        self.lsp_close(id);
        let b = self.buf_mut();
        b.kind = crate::syntax::by_name(name);
        b.syntax = None;
        self.start_syntax(id);
        self.lsp_open(id);
    }

    fn buffer_named(&self, s: &str) -> Result<BufId, String> {
        if let Some(id) = s.parse().ok().filter(|i| self.bufs.contains_key(i)) {
            return Ok(id);
        }
        if s == "#" {
            return self.win().alt.ok_or("There is no file before this one".into());
        }
        let v: Vec<BufId> = self
            .bufs
            .values()
            .filter(|b| b.is_file() && b.path.as_deref().is_some_and(|p| self.short_path(p).contains(s)))
            .map(|b| b.id)
            .collect();
        match v[..] {
            [one] => Ok(one),
            [] => Err(format!("No open file fits {s}")),
            _ => Err(format!("More than one open file fits {s}")),
        }
    }

    // ---- saving and leaving

    fn save_as(&mut self, id: BufId, path: PathBuf, lines: Option<(usize, usize)>) {
        let short = self.short_path(&path);
        let Some(b) = self.bufs.get_mut(&id) else { return };
        if b.is_file() && b.path.is_none() && lines.is_none() {
            b.path = Some(path.clone());
            b.kind = crate::syntax::detect(Some(&path), b.text.line(0));
            b.syntax = None;
            self.save(id, true);
            self.start_syntax(id);
            self.lsp_open(id);
            self.refresh_base(id);
            return;
        }
        let (x, y) = lines.unwrap_or((0, b.text.last()));
        let text = b.text.lines[x..=y].join("\n") + "\n";
        match crate::buffer::write_file(&path, text.as_bytes()) {
            Ok(()) => self.say(format!("Wrote {short}")),
            Err(e) => self.error(format!("Cannot write {short}: {e}")),
        }
    }

    /// Saves and formats at once, because the editor closes next.
    fn save_now(&mut self, id: BufId, force: bool) -> bool {
        if self.settings.format_on_save && self.bufs.get(&id).is_some_and(|b| b.is_file() && b.modified()) {
            self.format_now(id);
        }
        self.write(id, force)
    }

    pub fn save_all(&mut self) -> bool {
        let ids: Vec<BufId> = self.bufs.values().filter(|b| b.modified()).map(|b| b.id).collect();
        ids.into_iter().filter(|id| !self.save_now(*id, false)).count() == 0
    }

    /// Saves the file in this window and asks what is missing for it.
    fn save_here(&mut self, force: bool) {
        let id = self.buf_id();
        let b = self.buf();
        if b.is_file() && b.path.is_none() {
            return self.ask_name();
        }
        if !force && b.is_file() && (b.conflict || b.disk_changed()) {
            let text = format!("{} changed on disk after you opened it", b.name());
            return self.ask(text, &[('m', "Keep mine"), ('t', "Take the one on disk")], move |ed, c| match c {
                'm' => drop(ed.save(id, true)),
                't' => ed.reload(id),
                _ => {}
            });
        }
        self.save(id, force);
    }

    pub fn ask_name(&mut self) {
        let id = self.buf_id();
        let start = self.buf().path.as_deref().map(|p| self.short_path(p)).unwrap_or_default();
        self.prompt("Save as", &start, move |ed, s| {
            let path = ed.full_path(Path::new(&s));
            if path.exists() {
                return ed.error(format!("{s} exists already. Give another name"));
            }
            ed.save_as(id, path, None);
        });
    }

    /// Closes a file. Asks first when its text would be lost.
    pub fn close_file(&mut self, id: BufId, force: bool) {
        self.autosave(id);
        let Some(b) = self.bufs.get(&id).filter(|b| b.modified() && !force) else {
            self.close_buffer(id, force);
            return;
        };
        let (text, named) = (format!("{} is not saved", b.name()), b.path.is_some());
        self.ask(text, &[('s', "Save"), ('d', "Do not save")], move |ed, c| match c {
            's' if named => {
                if ed.save_now(id, false) {
                    ed.close_buffer(id, true);
                }
            }
            's' => ed.ask_name(),
            'd' => drop(ed.close_buffer(id, true)),
            _ => {}
        });
    }

    /// Closes the window. The last one ends Nib, and text that is not saved comes back at the next start.
    fn quit_window(&mut self) {
        let (w, id) = (self.win_id(), self.buf_id());
        self.autosave(id);
        self.close_window(w);
    }
}

/// A `:s///c` on its way through the lines.
struct Sub {
    pat: Pattern,
    with: String,
    all: bool,
    end: usize,
    at: Pos,
    count: usize,
}

/// Runs a shell command and gives what it prints.
fn shell(cmd: &str, input: Option<&str>, cwd: &Path) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(cwd)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let feed = input.zip(c.stdin.take()).map(|(i, mut w)| {
        let i = i.to_string();
        std::thread::spawn(move || w.write_all(i.as_bytes()))
    });
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    drop(feed.map(|f| f.join()));
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(if err.is_empty() { format!("{cmd} failed") } else { err })
    }
}

/// The full name of a command from a short form.
pub fn resolve(name: &str) -> Option<&'static str> {
    if let Some(c) = [">", "<", "&", "!"].into_iter().find(|c| *c == name) {
        return Some(c);
    }
    if name.is_empty() {
        return None;
    }
    let exact = CMDS.iter().find(|c| c.0 == name || c.1 == name);
    let alias = match name {
        "bN" => Some("bprevious"),
        "co" => Some("copy"),
        "tabN" => Some("tabprevious"),
        "W" => Some("write"),
        "Q" => Some("quit"),
        "colorscheme" | "colo" => Some("theme"),
        "display" | "di" => Some("registers"),
        "files" => Some("buffers"),
        "Gitgraph" => Some("GitGraph"),
        "bw" | "bwipeout" => Some("bdelete"),
        _ => None,
    };
    exact
        .map(|c| c.1)
        .or(alias)
        .or_else(|| CMDS.iter().find(|c| c.1.starts_with(name) && name.starts_with(c.0)).map(|c| c.1))
}

/// Splits `w! file` into the name, the bang and the rest.
pub fn split_name(s: &str) -> (&str, bool, &str) {
    let s = s.trim_start();
    let n = match s.chars().next() {
        Some('>' | '<' | '&' | '!') => 1,
        // `:s` and `:g` can stand right before their pattern, `:k` before its mark.
        _ => s.len() - s.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len(),
    };
    let (name, rest) = s.split_at(n);
    if n == 1 && name == "!" {
        return (name, false, rest);
    }
    match rest.strip_prefix('!') {
        Some(r) => (name, true, r.trim_start()),
        None => (name, false, rest.trim_start()),
    }
}

/// The place of `d` without a backslash before it.
fn find_free(s: &str, d: char) -> Option<usize> {
    let mut skip = false;
    s.char_indices()
        .find(|(_, c)| {
            let hit = *c == d && !skip;
            skip = *c == '\\' && !skip;
            hit
        })
        .map(|(i, _)| i)
}

fn split_bar(s: &str) -> (&str, Option<&str>) {
    match find_free(s, '|') {
        Some(i) => (s[..i].trim_end(), Some(&s[i + 1..])),
        None => (s, None),
    }
}

/// Splits `/old/new/flags`. The new text is `None` until its slash is there.
fn split_sub(args: &str) -> Option<(String, Option<String>, String)> {
    let d = args.chars().next().filter(|c| !c.is_alphanumeric() && !matches!(c, '&' | '|' | '"' | '\\' | ' '))?;
    let s = &args[d.len_utf8()..];
    // With another separator the pattern can hold plain slashes.
    let plain = |s: &str| if d == '/' { s.to_string() } else { s.replace(&format!("\\{d}"), &d.to_string()) };
    let Some(i) = find_free(s, d) else { return Some((plain(s), None, String::new())) };
    let rest = &s[i + d.len_utf8()..];
    let (with, flags) = match find_free(rest, d) {
        Some(j) => (&rest[..j], &rest[j + d.len_utf8()..]),
        None => (rest, ""),
    };
    Some((plain(&s[..i]), Some(plain(with).replace("\\/", "/")), flags.trim().to_string()))
}

/// `file:12` as people paste it from a compiler.
pub fn split_line(s: &str) -> (&str, Option<usize>) {
    if Path::new(s).exists() {
        return (s, None);
    }
    let mut parts = s.splitn(3, ':');
    let name = parts.next().unwrap_or(s);
    match parts.next().and_then(|l| l.parse::<usize>().ok()) {
        Some(l) => (name, Some(l.max(1) - 1)),
        None => (s, None),
    }
}

fn reg_count(args: &str) -> (Option<char>, Option<usize>) {
    let mut reg = None;
    let mut count = None;
    for a in args.split_whitespace() {
        match a.parse() {
            Ok(n) => count = Some(n),
            Err(_) => reg = a.chars().next(),
        }
    }
    (reg, count)
}

/// The next key after Ctrl+A: typing and deleting take the selected text away. True when that is all the key does.
pub fn replace_all(all: &mut bool, text: &mut String, at: &mut usize, k: Key) -> bool {
    if !std::mem::take(all) {
        return false;
    }
    let delete = matches!(k.code, Code::Backspace | Code::Delete) || k.is_ctrl('h') || k.is_ctrl('w');
    if delete || k.char().is_some() {
        text.clear();
    }
    if text.is_empty() || k.code == Code::Left {
        *at = 0;
    }
    delete
}

fn raw_key(c: char) -> Key {
    match c {
        '\x1b' => Key::ESC,
        '\r' | '\n' => Key::ENTER,
        '\t' => Key::new(Code::Tab),
        c if (c as u32) < 32 => Key::ctrl((c as u8 + 96) as char),
        c => Key::ch(c),
    }
}

/// All keys and commands as text.
fn help() -> String {
    let mut s = String::from(
        "You need none of these by heart. Space shows the tools and their keys, : finds a command by its name.\nFiles save themselves. To quit, close the window.\n\nKeys. n is normal mode, v is with a selection, o is after an operator like d.\n\n",
    );
    for e in crate::keymap::KEYS.iter() {
        s += &format!("  {:<4} {:<16} {}\n", e.modes, e.text.replace("<gt>", ">"), e.desc);
    }
    s += "\nVim commands that work after :\n\n";
    for (short, name, desc) in CMDS {
        let names = if short == name { format!(":{name}") } else { format!(":{short}, :{name}") };
        s += &format!("  {names:<22} {desc}\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_and_patterns_split() {
        assert_eq!(resolve("wq"), Some("wq"));
        assert_eq!(resolve("vsp"), Some("vsplit"));
        assert_eq!(resolve("tabe"), Some("tabedit"));
        assert_eq!(resolve("s"), Some("substitute"));
        assert_eq!(resolve("nope"), None);
        assert_eq!(split_name("w! a b"), ("w", true, "a b"));
        assert_eq!(split_sub("/a\\/b/c/g"), Some(("a\\/b".into(), Some("c".into()), "g".into())));
        assert_eq!(split_sub("#a/b#c/d#"), Some(("a/b".into(), Some("c/d".into()), "".into())));
        assert_eq!(split_bar("a\\|b | c"), ("a\\|b", Some(" c")));
    }
}
