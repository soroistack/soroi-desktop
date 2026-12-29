//! The search windows: files, text, open files, symbols and choices.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::buffer::{BufId, Buffer, Role};
use crate::command::replace_all;
use crate::editor::{Editor, Job, ListItem, Mode, Msg};
use crate::key::{Code, Input, Key};
use crate::syntax::{self, Syntax};
use crate::text::{Pos, Text, next_col, pos, prev_col, word_at};

#[derive(Clone, Debug, Default)]
pub struct Item {
    /// The text that is shown and searched.
    pub text: String,
    /// Muted text at the end of the row.
    pub note: String,
    pub path: Option<PathBuf>,
    pub at: Option<Pos>,
    pub severity: u8,
    pub buf: Option<BufId>,
    /// Bytes of the path at the start of the text.
    pub lead: usize,
}

type Chosen = Box<dyn FnOnce(&mut Editor, usize)>;

enum Kind {
    Files,
    /// Runs rg with these arguments for every query.
    Grep(Vec<String>),
    Symbols(BufId),
    Keymaps,
    Pickers,
    Choose(Option<Chosen>),
}

pub struct Preview {
    path: PathBuf,
    pub text: Text,
    pub syntax: Option<Syntax>,
    /// The line to show.
    pub line: Option<usize>,
    pub top: usize,
}

pub struct Picker {
    pub title: String,
    pub query: String,
    pub at: usize,
    /// The whole query is selected.
    pub all: bool,
    pub items: Vec<Item>,
    pub hits: Vec<u32>,
    ranks: Vec<Rank>,
    pub sel: usize,
    /// The first row that shows.
    pub top: usize,
    pub marked: BTreeSet<u32>,
    pub normal: bool,
    /// A small window without a preview.
    pub small: bool,
    pub loading: bool,
    /// The rows come from the query before. They stay until the first new ones are here.
    old: bool,
    kind: Kind,
    token: u64,
    pub preview: Option<Preview>,
    /// The file that the preview shows or a thread reads for it.
    asked: Option<PathBuf>,
    matcher: Matcher,
    wait: bool,
}

/// The score, the length of the text and the row. The best one comes first.
type Rank = (Reverse<u32>, usize, u32);

/// The rg that runs now. A new query stops it.
static RUNNING: Mutex<Option<Child>> = Mutex::new(None);

const GREP: [&str; 5] = ["-F", "-i", "--hidden", "--glob=!.git", "--max-columns=400"];

impl Preview {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

impl Picker {
    fn pattern(&self) -> Pattern {
        Pattern::parse(&self.query, CaseMatching::Ignore, Normalization::Smart)
    }

    /// The characters of an item that fit the query.
    pub fn marks(&mut self, i: u32) -> Vec<u32> {
        let mut out = Vec::new();
        if self.query.is_empty() {
            return out;
        }
        let text = &self.items[i as usize].text;
        if let Kind::Grep(_) = self.kind {
            let lead = self.items[i as usize].lead;
            let (low, q) = (text[lead..].to_lowercase(), self.query.to_lowercase());
            if low.len() == text.len() - lead {
                for (b, _) in low.match_indices(&q) {
                    let from = text[..lead + b].chars().count() as u32;
                    out.extend(from..from + q.chars().count() as u32);
                }
            }
            return out;
        }
        let mut chars = Vec::new();
        self.pattern().indices(Utf32Str::new(text, &mut chars), &mut self.matcher, &mut out);
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Finds the rows that fit the query. The rows before `from` keep their score.
    fn sift(&mut self, from: usize) {
        if from == 0 {
            self.hits.clear();
            self.ranks.clear();
        }
        if self.query.is_empty() || matches!(self.kind, Kind::Grep(_)) {
            self.hits.extend(from as u32..self.items.len() as u32);
        } else {
            self.ranks.extend(self.rank(from));
            // The parts are in order already, so this only joins them.
            self.ranks.sort();
            self.hits = self.ranks.iter().map(|r| r.2).collect();
        }
        self.sel = self.sel.min(self.hits.len().saturating_sub(1));
    }

    /// Scores the rows after `from` on all cores.
    fn rank(&self, from: usize) -> Vec<Rank> {
        let (pattern, config) = (&self.pattern(), &self.matcher.config);
        let items = &self.items[from..];
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let size = items.len().div_ceil(cores).max(2000);
        let part = |start: usize, items: &[Item]| {
            let (mut matcher, mut chars) = (Matcher::new(config.clone()), Vec::new());
            let mut v: Vec<Rank> = Vec::new();
            for (i, it) in items.iter().enumerate() {
                if let Some(s) = pattern.score(Utf32Str::new(&it.text, &mut chars), &mut matcher) {
                    v.push((Reverse(s), it.text.len(), (start + i) as u32));
                }
            }
            v.sort_unstable();
            v
        };
        std::thread::scope(|s| {
            let parts = items.chunks(size).enumerate();
            let parts: Vec<_> = parts.map(|(n, c)| s.spawn(move || part(from + n * size, c))).collect();
            parts.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        })
    }

    pub fn current(&self) -> Option<&Item> {
        self.hits.get(self.sel).map(|i| &self.items[*i as usize])
    }

    /// Shows the line of the selected row in the preview.
    fn aim_preview(&mut self) {
        let (path, line) = self.current().map_or((None, None), |i| (i.path.clone(), i.at.map(|a| a.line)));
        if let Some(v) = self.preview.as_mut().filter(|v| Some(&v.path) == path.as_ref() && v.line != line) {
            (v.line, v.top) = (line, line.map_or(0, |l| l.saturating_sub(12)));
        }
    }

    pub fn has_preview(&self) -> bool {
        !self.small && matches!(self.kind, Kind::Files | Kind::Grep(_) | Kind::Symbols(_))
    }
}

impl Editor {
    fn open_picker(&mut self, title: &str, kind: Kind, items: Vec<Item>) {
        let mut config = Config::DEFAULT;
        if matches!(kind, Kind::Files) {
            config.set_match_paths();
        }
        self.complete_token += 1;
        let mut p = Picker {
            title: title.into(),
            query: String::new(),
            at: 0,
            all: false,
            items,
            hits: Vec::new(),
            ranks: Vec::new(),
            sel: 0,
            top: 0,
            marked: BTreeSet::new(),
            normal: false,
            small: matches!(kind, Kind::Choose(_)),
            loading: false,
            old: false,
            kind,
            token: self.complete_token,
            preview: None,
            asked: None,
            matcher: Matcher::new(config),
            wait: false,
        };
        p.sift(0);
        self.picker = Some(p);
        self.mode = Mode::Pick;
        self.float = None;
        self.load_preview();
    }

    pub fn pick(&mut self, what: &str) {
        let cwd = self.cwd.clone();
        match what {
            "files" | "all files" => {
                let mut args = vec!["--files", "--hidden", "--glob=!.git"];
                if what == "all files" {
                    args.push("--no-ignore");
                }
                self.pick_files("Files", cwd, &args);
            }
            "dotfiles" => {
                let dir = crate::settings::home(&self.settings.dotfiles);
                self.pick_files("Dotfiles", dir, &["--files", "--hidden", "--glob=!.git"]);
            }
            "config" => {
                let f = crate::settings::config_file();
                let dir = f.parent().unwrap_or(&f).to_path_buf();
                if !f.exists() {
                    return self.command("Settings");
                }
                self.pick_files("Nib settings", dir, &["--files", "--hidden"]);
            }
            "recent" => {
                let items = self.recent.iter().filter(|p| p.is_file()).map(|p| self.file_item(p)).collect();
                self.open_picker("Recent files", Kind::Files, items);
            }
            "buffers" => {
                let me = self.buf_id();
                let mut v: Vec<&Buffer> = self
                    .bufs
                    .values()
                    .filter(|b| b.is_file() && b.id != me && b.used > 0 && b.path.is_some())
                    .collect();
                v.sort_by_key(|b| std::cmp::Reverse(b.used));
                let items = v
                    .into_iter()
                    .map(|b| Item {
                        buf: Some(b.id),
                        note: if b.modified() { "changed".into() } else { String::new() },
                        ..self.file_item(b.path.as_deref().unwrap_or(Path::new("")))
                    })
                    .collect();
                self.open_picker("Open files", Kind::Files, items);
            }
            "lines" => {
                let b = self.buf();
                let id = b.id;
                let lines = b.text.lines.iter().enumerate().filter(|(_, l)| !l.trim().is_empty());
                let items = lines
                    .map(|(i, l)| Item {
                        text: l.trim_end().to_string(),
                        note: (i + 1).to_string(),
                        at: Some(pos(i, 0)),
                        buf: Some(id),
                        ..Item::default()
                    })
                    .collect();
                self.open_picker("Lines in this file", Kind::Files, items);
                if let Some(p) = &mut self.picker {
                    p.small = true;
                    (p.preview, p.asked) = (None, None);
                    let here = self.wins[&self.tabs[self.tab].focus].cur.line;
                    p.sel = p.items.iter().rposition(|i| i.at.is_some_and(|a| a.line <= here)).unwrap_or(0);
                }
            }
            "grep" | "grep all" | "grep open" => {
                let mut args: Vec<String> = GREP.iter().map(|s| s.to_string()).collect();
                match what {
                    "grep all" => args.push("--no-ignore".into()),
                    "grep open" => {
                        let paths = self.bufs.values().filter(|b| b.is_file()).filter_map(|b| b.path.as_ref());
                        args.push("--".into());
                        args.extend(paths.filter(|p| p.is_file()).map(|p| p.display().to_string()));
                    }
                    _ => {}
                }
                let title = if what == "grep open" { "Text in open files" } else { "Text" };
                self.open_picker(title, Kind::Grep(args), vec![]);
            }
            "word" => {
                let picked = self.visual_span().map(|_| ());
                let s = self.line();
                let word = word_at(s, self.cur().col).filter(|_| picked.is_none()).map(|(a, b)| s[a..b].to_string());
                let Some(word) = word else { return };
                let mut args: Vec<String> = GREP[2..].iter().map(|s| s.to_string()).collect();
                args.extend(["-F".into(), "-w".into()]);
                self.open_picker("Word", Kind::Grep(args), vec![]);
                if let Some(p) = &mut self.picker {
                    (p.at, p.query) = (word.len(), word);
                }
                self.picker_changed();
            }
            "diagnostics" => {
                let items = self.diagnostic_items(None);
                self.pick_places("Diagnostics", items);
            }
            "resume" => match self.last_picker.take() {
                Some(mut p) => {
                    // The search can have closed before its preview was there.
                    p.asked = p.preview.as_ref().map(|v| v.path.clone());
                    self.picker = Some(p);
                    self.mode = Mode::Pick;
                    self.load_preview();
                }
                None => self.say("No search yet"),
            },
            "keymaps" => {
                let item = |e: &crate::keymap::Entry| {
                    let when = match e.modes {
                        m if m.contains('n') => "",
                        m if m.contains('i') => " (while typing)",
                        m if m.contains('v') => " (on a selection)",
                        _ => " (after an operator)",
                    };
                    let note = crate::key::pretty(&crate::key::parse_keys(e.text));
                    Item { text: format!("{}{when}", e.desc), note, ..Item::default() }
                };
                let items = crate::keymap::KEYS.iter().map(item).collect();
                self.open_picker("Keys", Kind::Keymaps, items);
            }
            "commands" => self.start_command(':', ""),
            "pickers" => {
                let items = PICKERS.iter().map(|p| Item { text: p.to_string(), ..Item::default() }).collect();
                self.open_picker("Searches", Kind::Pickers, items);
            }
            "workspace symbols" => {
                let id = self.buf_id();
                self.open_picker("Symbols in the project", Kind::Symbols(id), vec![]);
                self.picker_changed();
            }
            _ => {}
        }
    }

    fn file_item(&self, p: &Path) -> Item {
        let text = self.short_path(p);
        Item { text, path: Some(p.to_path_buf()), ..Item::default() }
    }

    pub fn pick_places(&mut self, title: &str, items: Vec<ListItem>) {
        if items.is_empty() {
            return self.say(format!("{title}: nothing"));
        }
        let mut title = title.to_string();
        title[..1].make_ascii_uppercase();
        let items = items
            .into_iter()
            .map(|i| {
                let lead = format!("{}:{}", self.short_path(&i.path), i.at.line + 1);
                Item {
                    text: format!("{lead}  {}", i.text),
                    lead: lead.len(),
                    path: Some(i.path),
                    at: Some(i.at),
                    severity: i.severity,
                    ..Item::default()
                }
            })
            .collect();
        self.open_picker(&title, Kind::Files, items);
    }

    pub fn pick_symbols(&mut self, items: Vec<ListItem>) {
        if items.is_empty() {
            return self.say("No symbols here");
        }
        let items =
            items.into_iter().map(|i| Item { text: i.text, path: Some(i.path), at: Some(i.at), ..Item::default() });
        let items = items.collect();
        self.open_picker("Symbols", Kind::Files, items);
    }

    /// Lets the person choose a row and runs `then` with its number.
    pub fn choose(&mut self, title: &str, items: Vec<Item>, then: impl FnOnce(&mut Editor, usize) + 'static) {
        self.open_picker(title, Kind::Choose(Some(Box::new(then))), items);
    }

    /// Lists files on a thread. They show up while the list still grows.
    fn pick_files(&mut self, title: &str, dir: PathBuf, args: &[&str]) {
        self.open_picker(title, Kind::Files, vec![]);
        let own = dir != self.cwd;
        let cwd = dir.clone();
        let line = move |l: &str| {
            let path = dir.join(l);
            let text = if own { crate::settings::tilde(&path) } else { l.to_string() };
            Some(Item { text, path: Some(path), ..Item::default() })
        };
        let mut c = Command::new("rg");
        c.args(args).current_dir(&cwd);
        self.stream(c, line);
    }

    /// Runs a program and adds its lines to the picker in parts.
    fn stream(&mut self, mut c: Command, line: impl Fn(&str) -> Option<Item> + Send + 'static) {
        let Some(p) = &mut self.picker else { return };
        p.loading = true;
        let token = p.token;
        let tx = self.tx.clone();
        stop_running();
        let child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(_) => {
                p.loading = false;
                return self.error("rg is not installed. Install ripgrep to search".into());
            }
        };
        let out = child.stdout.take();
        if let Ok(mut r) = RUNNING.lock() {
            *r = Some(child);
        }
        std::thread::spawn(move || {
            let Some(out) = out else { return };
            let send = |items: Vec<Item>, done: bool| {
                let job: Job = Box::new(move |ed| ed.picker_add(token, items, done));
                tx.send(Msg::Job(job)).is_ok()
            };
            let mut part = Vec::new();
            let mut n = 0;
            let mut size = 100;
            let mut buf = Vec::new();
            let mut r = BufReader::new(out);
            while matches!(r.read_until(b'\n', &mut buf), Ok(k) if k > 0) {
                let s = String::from_utf8_lossy(&buf);
                part.extend(line(s.trim_end_matches(['\n', '\r'])));
                buf.clear();
                n += 1;
                if part.len() >= size {
                    size = 10_000;
                    if !send(std::mem::take(&mut part), false) {
                        return;
                    }
                }
                if n >= 1_000_000 {
                    break;
                }
            }
            send(part, true);
        });
    }

    fn picker_add(&mut self, token: u64, items: Vec<Item>, done: bool) {
        let Some(p) = self.picker.as_mut().filter(|p| p.token == token) else { return };
        if std::mem::take(&mut p.old) {
            p.items.clear();
        }
        let from = p.items.len();
        p.items.extend(items);
        p.loading = !done;
        p.sift(from);
        self.dirty = true;
        self.load_preview();
    }

    /// Runs what depends on the query.
    fn picker_changed(&mut self) {
        let Some(p) = &mut self.picker else { return };
        (p.sel, p.top) = (0, 0);
        match &p.kind {
            Kind::Grep(args) => {
                self.complete_token += 1;
                p.token = self.complete_token;
                p.old = true;
                p.marked.clear();
                p.loading = false;
                if p.query.is_empty() {
                    stop_running();
                    p.items.clear();
                    p.sift(0);
                    return self.load_preview();
                }
                let mut c = Command::new("rg");
                c.args([
                    "--color=never",
                    "--no-heading",
                    "--with-filename",
                    "--line-number",
                    "--column",
                    "--null",
                    "--sort=path",
                ]);
                let cut = args.iter().position(|a| a == "--").unwrap_or(args.len());
                c.args(&args[..cut]).arg("-e").arg(&p.query).args(&args[cut..]).current_dir(&self.cwd);
                if cut == args.len() {
                    c.args(["--", "."]);
                }
                let cwd = self.cwd.clone();
                self.stream(c, move |l| {
                    let (path, rest) = l.split_once('\0')?;
                    let mut n = rest.splitn(3, ':');
                    let (line, col, text) =
                        (n.next()?.parse::<usize>().ok()?, n.next()?.parse::<usize>().ok()?, n.next()?);
                    let full = cwd.join(path.strip_prefix("./").unwrap_or(path));
                    let short = full.strip_prefix(&cwd).unwrap_or(&full).display().to_string();
                    let lead = format!("{short}:{line}:{col}");
                    Some(Item {
                        text: format!("{lead}  {}", text.trim_start()),
                        lead: lead.len(),
                        path: Some(full),
                        at: Some(pos(line - 1, col - 1)),
                        ..Item::default()
                    })
                });
            }
            Kind::Symbols(id) => {
                let (id, query, token) = (*id, p.query.clone(), p.token);
                self.ask_symbols(id, &query, move |ed, items| {
                    if let Some(p) = ed.picker.as_mut().filter(|p| p.token == token) {
                        p.items = items
                            .into_iter()
                            .map(|i| Item {
                                text: i.text,
                                note: crate::settings::tilde(&i.path),
                                path: Some(i.path),
                                at: Some(i.at),
                                ..Item::default()
                            })
                            .collect();
                        p.sift(0);
                        ed.load_preview();
                    }
                });
            }
            _ => {
                p.sift(0);
                self.load_preview();
            }
        }
    }

    pub fn picker_input(&mut self, i: Input) {
        let Some(p) = &mut self.picker else {
            self.mode = Mode::Normal;
            return;
        };
        let k = match i {
            Input::Key(k) => k,
            Input::Text(t) => {
                let t = t.replace(['\n', '\r'], " ");
                if std::mem::take(&mut p.all) {
                    p.query.clear();
                    p.at = 0;
                }
                p.query.insert_str(p.at, &t);
                p.at += t.len();
                return self.picker_changed();
            }
            Input::Erase(_) => return,
        };
        if std::mem::take(&mut p.wait) {
            let text = k.char().and_then(|c| self.regs.get(Some(c))).map(|r| r.text.replace('\n', " "));
            if let (Some(t), Some(p)) = (text, &mut self.picker) {
                p.query.insert_str(p.at, &t);
                p.at += t.len();
                self.picker_changed();
            }
            return;
        }
        if replace_all(&mut p.all, &mut p.query, &mut p.at, k) {
            return self.picker_changed();
        }
        let half = 10;
        match k {
            // Escape leaves at once. Ctrl+O gives the keys of normal mode for the rows.
            Key::ESC => self.close_picker(),
            k if k.is_ctrl('o') => p.normal = !p.normal,
            k if k.is_ctrl('c') => self.close_picker(),
            Key { code: Code::Enter, .. } => self.picker_open(' '),
            k if k.is_ctrl('x') => self.picker_open('x'),
            k if k.is_ctrl('v') => self.picker_open('v'),
            k if k.is_ctrl('t') => self.picker_open('t'),
            k if k.is_ctrl('q') => self.picker_list(),
            k if k.is_ctrl('n') || k.is_ctrl('j') || k.code == Code::Down => self.picker_step(1),
            k if k.is_ctrl('p') || k.is_ctrl('k') || k.code == Code::Up => self.picker_step(-1),
            k if k.code == Code::Tab || k.code == Code::BackTab => {
                if let Some(i) = p.hits.get(p.sel).copied()
                    && !p.marked.remove(&i)
                {
                    p.marked.insert(i);
                }
                self.picker_step(if k.code == Code::Tab { 1 } else { -1 });
            }
            k if k.is_ctrl('d') || k.is_ctrl('u') => {
                if let Some(v) = &mut p.preview {
                    let by = if k.is_ctrl('d') { half } else { -half };
                    v.top = v.top.saturating_add_signed(by).min(v.text.last());
                }
            }
            k if k.is_ctrl('f') || k.code == Code::PageDown => self.picker_step(half),
            k if k.is_ctrl('b') || k.code == Code::PageUp => self.picker_step(-half),
            k if k.alt && k.code == Code::Char('d') => {
                if let Some((i, b)) = p.hits.get(p.sel).copied().and_then(|i| Some((i, p.items[i as usize].buf?))) {
                    p.items.remove(i as usize);
                    p.sift(0);
                    self.close_buffer(b, false);
                    self.load_preview();
                }
            }
            k if p.normal => match k.char() {
                Some('j') => self.picker_step(1),
                Some('k') => self.picker_step(-1),
                Some('q') => self.close_picker(),
                Some('g') => self.picker_step(isize::MIN / 2),
                Some('G') => self.picker_step(isize::MAX / 2),
                Some('i' | 'a' | 'A') => p.normal = false,
                _ => {}
            },
            k if k.is_ctrl('r') => p.wait = true,
            k if k.code == Code::Left => p.at = prev_col(&p.query, p.at),
            k if k.code == Code::Right => p.at = next_col(&p.query, p.at),
            k if k.is_ctrl('a') => (p.all, p.at) = (!p.query.is_empty(), p.query.len()),
            k if k.code == Code::Home => p.at = 0,
            k if k.is_ctrl('e') || k.code == Code::End => p.at = p.query.len(),
            k if k.is_ctrl('w') || (k.code == Code::Backspace && (k.ctrl || k.alt)) => {
                let cut = p.query[..p.at].trim_end();
                let to =
                    cut.rfind(|c: char| !c.is_alphanumeric()).map_or(0, |i| if i + 1 == cut.len() { i } else { i + 1 });
                p.query.replace_range(to..p.at, "");
                p.at = to;
                self.picker_changed();
            }
            k if k.code == Code::Backspace || k.is_ctrl('h') => {
                let to = prev_col(&p.query, p.at);
                if to < p.at {
                    p.query.replace_range(to..p.at, "");
                    p.at = to;
                    self.picker_changed();
                }
            }
            k => {
                if let Some(c) = k.char() {
                    p.query.insert(p.at, c);
                    p.at += c.len_utf8();
                    self.picker_changed();
                }
            }
        }
    }

    pub fn picker_step(&mut self, by: isize) {
        if let Some(p) = &mut self.picker {
            p.sel = p.sel.saturating_add_signed(by).min(p.hits.len().saturating_sub(1));
            self.load_preview();
        }
    }

    fn close_picker(&mut self) {
        stop_running();
        self.mode = Mode::Normal;
        if let Some(p) = self.picker.take()
            && !matches!(p.kind, Kind::Choose(_))
        {
            self.last_picker = Some(p);
        }
    }

    fn picker_open(&mut self, how: char) {
        let Some(p) = &mut self.picker else { return };
        let Some(i) = p.hits.get(p.sel).copied() else { return };
        let item = p.items[i as usize].clone();
        match &mut p.kind {
            Kind::Choose(then) => {
                let then = then.take();
                self.close_picker();
                if let Some(f) = then {
                    f(self, i as usize);
                }
                return;
            }
            Kind::Keymaps => {
                self.close_picker();
                let keys: Vec<Input> = crate::keymap::KEYS[i as usize].keys.iter().map(|k| Input::Key(*k)).collect();
                return self.feed(&keys);
            }
            Kind::Pickers => {
                self.close_picker();
                return self.pick(PICKERS[i as usize]);
            }
            _ => {}
        }
        let marked: Vec<Item> = p.marked.iter().filter(|m| **m != i).map(|m| p.items[*m as usize].clone()).collect();
        self.close_picker();
        for m in marked {
            if let Some(p) = &m.path {
                self.open(p);
            }
        }
        self.push_jump();
        self.focus_file_window();
        match how {
            't' => {
                let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                self.new_tab(b);
            }
            'x' | 'v' => drop(self.split(how == 'v')),
            _ => {}
        }
        let ok = match (item.buf, &item.path) {
            (Some(b), _) if self.bufs.contains_key(&b) => {
                self.show(b);
                true
            }
            (_, Some(p)) => self.open(p),
            _ => false,
        };
        if ok && let Some(p) = item.at {
            let id = self.buf_id();
            let line = p.line.min(self.buf().text.last());
            let col = if p.col == 0 { crate::text::first_nonblank(self.buf().text.line(line)) } else { p.col };
            self.go(id, pos(line, col));
            self.center();
        }
    }

    /// Moves the marked rows, or all of them, to the list window.
    fn picker_list(&mut self) {
        let Some(p) = &self.picker else { return };
        let rows: Vec<u32> = if p.marked.is_empty() { p.hits.clone() } else { p.marked.iter().copied().collect() };
        let items = rows
            .into_iter()
            .map(|i| &p.items[i as usize])
            .filter_map(|i| {
                let text = i.at.and(i.text.get(i.lead..)).unwrap_or("").trim().to_string();
                Some(ListItem { path: i.path.clone()?, at: i.at.unwrap_or_default(), text, severity: i.severity })
            })
            .collect();
        let title = p.title.clone();
        self.close_picker();
        self.show_list(&title, items);
    }

    /// Reads the file of the selected row on a thread. The preview before it stays until then.
    fn load_preview(&mut self) {
        let Some(p) = &mut self.picker else { return };
        if !p.has_preview() {
            return;
        }
        let Some(item) = p.current() else {
            (p.preview, p.asked) = (None, None);
            return;
        };
        let Some(path) = item.path.clone() else { return };
        if p.asked.as_ref() == Some(&path) {
            return p.aim_preview();
        }
        p.asked = Some(path.clone());
        let open = self.bufs.values().find(|b| b.is_file() && b.path.as_deref() == Some(&path)).map(|b| b.text.clone());
        self.spawn(move || {
            let text = open.unwrap_or_else(|| read_some(&path));
            let kind = syntax::detect(Some(&path), text.line(0));
            let mut syntax = None;
            if !text.has_long_lines() {
                for g in syntax::needed(kind) {
                    syntax::load(g);
                }
                syntax = Syntax::new(kind, &text);
                // Code inside the file, as in Markdown, loads its own grammar here and not while Nib draws.
                if let Some(s) = &mut syntax {
                    s.rows(&text, 0, 0..text.len().min(100));
                }
            }
            Box::new(move |ed| {
                if let Some(p) = ed.picker.as_mut().filter(|p| p.asked.as_ref() == Some(&path)) {
                    p.preview = Some(Preview { path, text, syntax, line: None, top: 0 });
                    p.aim_preview();
                }
            })
        });
    }
}

fn stop_running() {
    if let Ok(mut r) = RUNNING.lock()
        && let Some(mut c) = r.take()
    {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// The text of a file for the preview. Big and binary files give a note.
fn read_some(path: &Path) -> Text {
    use std::io::Read;
    let Ok(f) = std::fs::File::open(path) else { return Text::new("The file is gone") };
    let mut b = Vec::new();
    let _ = f.take(400_000).read_to_end(&mut b);
    if b.iter().take(8000).any(|c| *c == 0) {
        return Text::new("Not a text file");
    }
    Text::new(&String::from_utf8_lossy(&b).replace("\r\n", "\n"))
}

const PICKERS: [&str; 15] = [
    "files",
    "all files",
    "grep",
    "grep all",
    "grep open",
    "word",
    "buffers",
    "recent",
    "lines",
    "diagnostics",
    "workspace symbols",
    "keymaps",
    "commands",
    "config",
    "dotfiles",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Tx;
    use crate::key::parse_keys;

    #[test]
    fn select_all_replaces_the_query_and_late_rows_take_their_place() {
        let (to, _rx) = std::sync::mpsc::channel();
        let tx = Tx { to, window: Default::default() };
        let mut ed = Editor::new((60, 20), Default::default(), std::env::temp_dir(), tx);
        let row = |s: &&str| Item { text: s.to_string(), ..Item::default() };
        let shown = |ed: &Editor| {
            let p = ed.picker.as_ref().unwrap();
            p.hits.iter().map(|i| p.items[*i as usize].text.clone()).collect::<Vec<_>>().join(" ")
        };
        let press = |ed: &mut Editor, keys: &str| parse_keys(keys).into_iter().for_each(|k| ed.key(k));
        ed.choose("Pick", ["beta", "a-l-p", "alpine"].iter().map(row).collect(), |_, _| {});
        press(&mut ed, "beta<C-a>alp");
        assert_eq!(shown(&ed), "alpine a-l-p");
        let token = ed.picker.as_ref().unwrap().token;
        ed.picker_add(token, ["gamma", "alp"].iter().map(row).collect(), true);
        assert_eq!(shown(&ed), "alp alpine a-l-p");
        press(&mut ed, "<C-a><BS>");
        assert_eq!(shown(&ed), "beta a-l-p alpine gamma alp");
        press(&mut ed, "<Esc>/one<C-a>two");
        assert_eq!(ed.cmdline.as_ref().unwrap().text, "two");
    }
}
