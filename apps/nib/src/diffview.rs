//! Git changes side by side, commit history, blame, and staging of hunks.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::buffer::{BufId, Buffer, Role};
use crate::color::Style;
use crate::editor::{Editor, Float};
use crate::git::{self, Hunk};
use crate::key::{Code, Key};
use crate::panel;
use crate::text::{Pos, first_nonblank, pos};
use crate::why::Note;
use crate::window::{Node, Tab, WinId};

/// The tree without files, as the parent of the first commit.
const EMPTY: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// Lines around a change that stay visible.
const AROUND: usize = 6;

#[derive(Clone, PartialEq, Debug)]
pub struct DiffFile {
    pub path: PathBuf,
    /// The old name of a moved file.
    from: Option<PathBuf>,
    status: char,
    staged: bool,
    counts: (usize, usize),
}

struct Commit {
    hash: String,
    author: String,
    time: i64,
    refs: String,
    subject: String,
    files: Vec<DiffFile>,
    open: bool,
}

/// What is compared.
#[derive(Clone, PartialEq, Debug)]
enum What {
    /// The files on disk with the index, or with a commit.
    Work(Option<String>),
    Commits(String, String),
    /// The commits of a repository or of one file.
    History(Option<PathBuf>, Option<(usize, usize)>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Row {
    /// Line numbers on both sides. The flag is true when the line differs.
    Line {
        old: Option<usize>,
        new: Option<usize>,
        changed: bool,
    },
    Fold {
        old: Range<usize>,
        new: Range<usize>,
    },
    /// A line of a note: the hunk and the row in it.
    Note {
        hunk: usize,
        line: usize,
    },
    /// A line of a comment of the person.
    Comment(usize),
}

impl Row {
    pub fn line(&self, side: usize) -> Option<usize> {
        match self {
            Row::Line { old, new, .. } => {
                if side == 0 {
                    *old
                } else {
                    *new
                }
            }
            Row::Fold { old, new } => Some(if side == 0 { old.start } else { new.start }),
            Row::Note { .. } | Row::Comment(_) => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Text,
    Commit(usize),
    /// The commit and the file in it.
    File(Option<usize>, usize),
    /// A folder: a file in it and how many names its path has.
    Dir(usize, usize),
}

/// Where the last review stopped.
pub struct Left {
    what: What,
    /// The file that was open outside of the review.
    here: Option<PathBuf>,
    path: PathBuf,
    line: usize,
}

/// The buffers, their versions, the notes and the width that the rows were made from.
type Seen = (BufId, u64, BufId, u64, (u64, u64, usize), usize);

pub struct DiffView {
    root: PathBuf,
    what: What,
    files: Vec<DiffFile>,
    commits: Vec<Commit>,
    entries: Vec<Entry>,
    at: Option<(Option<usize>, usize)>,
    tree: bool,
    panel_buf: BufId,
    pub shown: Vec<panel::Row>,
    /// The commit of the new side, when a range of commits is compared.
    tip: Option<String>,
    /// When the files were last read. None while a thread reads them.
    read: Option<Instant>,
    /// The comments of the file as lines of text.
    pub comments: Vec<String>,
    pub wins: [WinId; 2],
    pub rows: Vec<Row>,
    pub top: usize,
    pub hunks: Vec<Hunk>,
    pub notes: HashMap<usize, Vec<Note>>,
    seen: Option<Seen>,
    /// Folds that are open, by the first old line.
    open: HashSet<usize>,
    pub all: bool,
    folds: usize,
    /// Closed folders of the panel.
    shut: HashSet<PathBuf>,
}

fn folders(p: &Path) -> Vec<String> {
    p.parent().into_iter().flat_map(Path::components).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()
}

/// The order of the file tree: folders first, names without case.
fn tree_order(a: &DiffFile, b: &DiffFile) -> std::cmp::Ordering {
    let key = |f: &DiffFile| {
        let up = folders(&f.path).into_iter().map(|n| (false, n.to_lowercase(), n));
        let name = f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        up.chain([(true, name.to_lowercase(), name.clone())]).collect::<Vec<_>>()
    };
    key(a).cmp(&key(b))
}

/// The files as a tree: each row with its depth, and the name of a folder. Folders that hold only one folder share a row.
fn tree_rows(files: &[(usize, &DiffFile)], shut: &HashSet<PathBuf>) -> Vec<(usize, Entry, String)> {
    fn walk(
        files: &[(usize, Vec<String>)],
        up: usize,
        depth: usize,
        shut: &HashSet<PathBuf>,
        out: &mut Vec<(usize, Entry, String)>,
    ) {
        let mut i = 0;
        while let Some((id, dirs)) = files.get(i) {
            if dirs.len() == up {
                out.push((depth, Entry::File(None, *id), String::new()));
                i += 1;
                continue;
            }
            let n = files[i..].iter().take_while(|f| f.1.get(up) == Some(&dirs[up])).count();
            let own = &files[i..i + n];
            let same = |f: &(usize, Vec<String>)| f.1.iter().zip(dirs).take_while(|(a, b)| a == b).count();
            let end = own.iter().map(same).min().unwrap_or(up + 1);
            out.push((depth, Entry::Dir(*id, end), dirs[up..end].join("/")));
            if !shut.contains(&dirs[..end].iter().collect::<PathBuf>()) {
                walk(own, end, depth + 1, shut, out);
            }
            i += n;
        }
    }
    let files: Vec<_> = files.iter().map(|(i, f)| (*i, folders(&f.path))).collect();
    let mut out = Vec::new();
    walk(&files, 0, 0, shut, &mut out);
    out
}

/// Reads `--name-status -z` and `--numstat -z` output.
fn read_files(root: &Path, args: &[&str], staged: bool) -> Vec<DiffFile> {
    let mut all = vec!["-c", "core.quotepath=off", "diff", "-M", "-z", "--name-status"];
    all.extend(args);
    let mut v = name_status(&git::text(root, &all).unwrap_or_default(), staged);
    all[5] = "--numstat";
    let nums = git::text(root, &all).unwrap_or_default();
    let mut parts = nums.split('\0');
    let mut i = 0;
    while let Some(p) = parts.next().filter(|p| !p.is_empty()) {
        let mut f = p.splitn(3, '\t');
        let mut n = || f.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let counts = (n(), n());
        if f.next().is_some_and(str::is_empty) {
            // A moved file has its two names in own fields.
            parts.next();
            parts.next();
        }
        if let Some(d) = v.get_mut(i) {
            d.counts = counts;
        }
        i += 1;
    }
    v.sort_by(tree_order);
    v
}

fn name_status(s: &str, staged: bool) -> Vec<DiffFile> {
    let mut parts = s.split('\0');
    let mut v = Vec::new();
    while let Some(p) = parts.next().map(str::trim_start).filter(|p| !p.is_empty()) {
        let status = p.chars().next().unwrap_or('M');
        let moved = matches!(status, 'R' | 'C');
        let first = parts.next().map(PathBuf::from).unwrap_or_default();
        let (from, path) =
            if moved { (Some(first), parts.next().map(PathBuf::from).unwrap_or_default()) } else { (None, first) };
        // A file with a merge conflict comes twice.
        if v.iter().any(|x: &DiffFile| x.path == path) {
            continue;
        }
        v.push(DiffFile { path, from, status, staged, counts: (0, 0) });
    }
    v
}

fn work_files(root: &Path, base: &Option<String>) -> Vec<DiffFile> {
    let mut v = match base {
        Some(b) => read_files(root, &[b, "--"], false),
        None => read_files(root, &["--"], false),
    };
    let new = git::text(root, &["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default();
    v.extend(new.split('\0').filter(|p| !p.is_empty()).map(|p| {
        let text = std::fs::read(root.join(p)).unwrap_or_default();
        let lines = if text.len() < 2_000_000 { text.iter().filter(|b| **b == b'\n').count() } else { 0 };
        DiffFile { path: p.into(), from: None, status: '?', staged: false, counts: (lines, 0) }
    }));
    v.sort_by(tree_order);
    if base.is_none() {
        v.extend(read_files(root, &["--cached", "--"], true));
    }
    v
}

fn read_commits(root: &Path, path: &Option<PathBuf>, lines: Option<(usize, usize)>) -> Vec<Commit> {
    let format = "--format=%x01%H%x1f%an%x1f%at%x1f%D%x1f%s%x00";
    let name = path.as_ref().map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string());
    let area = lines.zip(name.clone()).map(|((a, b), n)| format!("-L{},{}:{n}", a + 1, b.max(a + 1)));
    let mut args = vec!["-c", "core.quotepath=off", "log", "-n", "500", format];
    match (&area, &name) {
        // git cannot name the files of a line history.
        (Some(a), _) => args.extend(["-s", a]),
        (_, Some(n)) => args.extend(["--name-status", "-z", "--follow", "--", n]),
        _ => args.extend(["--name-status", "-z", "-M", "--diff-merges=first-parent"]),
    }
    let out = git::text(root, &args).unwrap_or_default();
    out.split('\u{1}')
        .filter_map(|c| {
            let (head, rest) = c.split_once('\0')?;
            let mut f = head.split('\u{1f}').map(String::from);
            let (hash, author, time) = (f.next()?, f.next()?, f.next()?.parse().ok()?);
            let (refs, subject) = (f.next()?, f.next()?);
            let mut files = name_status(rest.trim_start_matches(['\0', '\n']), false);
            if let (true, Some(n)) = (area.is_some(), &name) {
                files = vec![DiffFile { path: n.into(), from: None, status: 'M', staged: false, counts: (0, 0) }];
            }
            Some(Commit { hash, author, time, refs, subject, files, open: false })
        })
        .collect()
}

/// Pairs the lines of a hunk, so similar lines stand next to each other.
fn pair_up(old: &[String], new: &[String], h: &Hunk) -> Vec<(Option<usize>, Option<usize>)> {
    let (n, m) = (h.old.len(), h.new.len());
    let plain = |i: usize| (h.old.clone().nth(i), h.new.clone().nth(i));
    if n == m || n == 0 || m == 0 || n * m > 4000 {
        return (0..n.max(m)).map(plain).collect();
    }
    let like = |i: usize, j: usize| -> i32 {
        let (a, b) = (old[h.old.start + i].trim(), new[h.new.start + j].trim());
        if a == b {
            return 100;
        }
        let (x, y) = git::inner(a, b);
        let same = (a.len() - x.len()) + (b.len() - y.len());
        let part = (same * 100 / (a.len() + b.len()).max(1)) as i32;
        if part >= 40 { part } else { -1 }
    };
    // The best sum of likeness for the rest of both sides.
    let mut best = vec![vec![0i32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            best[i][j] = best[i + 1][j].max(best[i][j + 1]).max(like(i, j) + best[i + 1][j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    let mut loose: (Vec<usize>, Vec<usize>) = Default::default();
    let flush = |l: &mut (Vec<usize>, Vec<usize>), out: &mut Vec<_>| {
        for k in 0..l.0.len().max(l.1.len()) {
            out.push((l.0.get(k).copied(), l.1.get(k).copied()));
        }
        l.0.clear();
        l.1.clear();
    };
    while i < n || j < m {
        let s = if i < n && j < m { like(i, j) } else { -1 };
        if s >= 0 && best[i][j] == s + best[i + 1][j + 1] {
            flush(&mut loose, &mut out);
            out.push((Some(h.old.start + i), Some(h.new.start + j)));
            (i, j) = (i + 1, j + 1);
        } else if j < m && (i >= n || best[i][j] == best[i][j + 1]) {
            loose.1.push(h.new.start + j);
            j += 1;
        } else {
            loose.0.push(h.old.start + i);
            i += 1;
        }
    }
    flush(&mut loose, &mut out);
    out
}

/// The rows of both sides. `open` tells if a fold that starts at an old line is open.
pub fn rows(
    old: &[String],
    new: &[String],
    hunks: &[Hunk],
    open: impl Fn(usize) -> bool,
    notes: &HashMap<usize, usize>,
) -> Vec<Row> {
    let mut out = Vec::new();
    let (mut a, mut b) = (0, 0);
    let same = |out: &mut Vec<Row>, a: usize, b: usize, n: usize, first: bool, last: bool| {
        let head = if first { 0 } else { AROUND.min(n) };
        let tail = if last { 0 } else { AROUND.min(n - head) };
        let mid = n - head - tail;
        let folded = mid > 1 && !open(a + head);
        for k in 0..n {
            if folded && k == head {
                out.push(Row::Fold { old: a + head..a + head + mid, new: b + head..b + head + mid });
            }
            if !(folded && k >= head && k < head + mid) {
                out.push(Row::Line { old: Some(a + k), new: Some(b + k), changed: false });
            }
        }
    };
    for (i, h) in hunks.iter().enumerate() {
        same(&mut out, a, b, h.old.start - a, i == 0, false);
        out.extend((0..notes.get(&i).copied().unwrap_or(0)).map(|line| Row::Note { hunk: i, line }));
        out.extend(pair_up(old, new, h).into_iter().map(|(old, new)| Row::Line { old, new, changed: true }));
        (a, b) = (h.old.end, h.new.end);
    }
    same(&mut out, a, b, old.len() - a, hunks.is_empty(), true);
    out
}

impl DiffView {
    fn file(&self) -> Option<&DiffFile> {
        self.file_at(self.at?)
    }

    fn file_at(&self, (c, i): (Option<usize>, usize)) -> Option<&DiffFile> {
        match c {
            Some(c) => self.commits.get(c)?.files.get(i),
            None => self.files.get(i),
        }
    }

    /// The commit the new side is from. None for the files on disk.
    fn commit(&self, c: Option<usize>) -> Option<String> {
        c.map(|c| self.commits[c].hash.clone()).or_else(|| self.tip.clone())
    }

    /// Every file, in the order of the panel.
    fn places(&self) -> Vec<(Option<usize>, usize)> {
        if self.commits.is_empty() {
            return (0..self.files.len()).map(|i| (None, i)).collect();
        }
        self.commits.iter().enumerate().flat_map(|(c, x)| (0..x.files.len()).map(move |i| (Some(c), i))).collect()
    }

    /// The row that shows a line. A line in a fold gives the fold.
    pub fn row_of(&self, side: usize, line: usize) -> usize {
        let hit = self.rows.iter().position(|r| match r {
            Row::Fold { old, new } => (if side == 0 { old } else { new }).contains(&line),
            r => r.line(side) == Some(line),
        });
        hit.unwrap_or(self.rows.len().saturating_sub(1))
    }

    /// The line at a row, or the nearest one before it.
    fn line_at(&self, side: usize, row: usize) -> usize {
        let upto = &self.rows[..(row + 1).min(self.rows.len())];
        upto.iter()
            .rev()
            .find_map(|r| r.line(side))
            .or_else(|| self.rows.iter().find_map(|r| r.line(side)))
            .unwrap_or(0)
    }

    /// The first rows of the changes.
    fn starts(&self) -> Vec<usize> {
        let changed = |i: usize| matches!(self.rows[i], Row::Line { changed: true, .. });
        (0..self.rows.len()).filter(|i| changed(*i) && (*i == 0 || !changed(*i - 1))).collect()
    }

    pub fn name(&self) -> String {
        match &self.what {
            What::Work(None) => "Changes".into(),
            What::Work(Some(b)) => format!("Changes since {b}"),
            What::Commits(a, b) if one_commit(a, b) => short(b).into(),
            What::Commits(a, b) => format!("{}..{}", short(a), short(b)),
            What::History(None, _) => "History".into(),
            What::History(Some(p), _) => format!("History of {}", p.file_name().unwrap_or_default().to_string_lossy()),
        }
    }
}

fn one_commit(a: &str, b: &str) -> bool {
    a == EMPTY || a.strip_suffix('^') == Some(b)
}

fn short(rev: &str) -> &str {
    if rev.len() >= 40 && rev.bytes().take(40).all(|b| b.is_ascii_hexdigit()) { &rev[..8] } else { rev }
}

impl Editor {
    fn diff_mut(&mut self) -> Option<&mut DiffView> {
        let t = self.tab;
        self.tabs[t].diff.as_mut()
    }

    fn git_root(&mut self) -> Option<PathBuf> {
        let dir = self.buf().path.as_deref().and_then(|p| p.parent()).filter(|p| p.is_dir()).unwrap_or(&self.cwd);
        let root = git::repo(dir).or_else(|| git::repo(&self.cwd));
        if root.is_none() {
            self.error("Not in a git repository".into());
        }
        if self.repo.is_none() {
            self.repo = root.clone();
        }
        root.map(|r| r.root)
    }

    /// Opens a diff: the work tree, a commit with `x^!`, or a range like `main..HEAD`.
    pub fn open_diff(&mut self, args: &str) {
        let Some(root) = self.git_root() else { return };
        let args = args.trim();
        let or_head = |s: &str| if s.is_empty() { "HEAD".to_string() } else { s.to_string() };
        let what = if let Some(c) = args.strip_suffix("^!") {
            let parent = format!("{c}^");
            let known = git::run(&root, &["rev-parse", "-q", "--verify", &parent]).is_ok();
            What::Commits(if known { parent } else { EMPTY.into() }, c.into())
        } else if let Some((a, b)) = args.split_once("...") {
            match git::text(&root, &["merge-base", &or_head(a), &or_head(b)]) {
                Ok(base) => What::Commits(base.trim().into(), or_head(b)),
                Err(e) => return self.error(e),
            }
        } else if let Some((a, b)) = args.split_once("..") {
            What::Commits(or_head(a), or_head(b))
        } else if args.is_empty() {
            What::Work(None)
        } else if git::run(&root, &["rev-parse", "-q", "--verify", args]).is_ok() {
            What::Work(Some(args.into()))
        } else {
            return self.error(format!("git does not know {args}"));
        };
        self.start_diff(root, what);
    }

    pub fn open_history(&mut self, path: Option<PathBuf>, lines: Option<(usize, usize)>) {
        let Some(root) = self.git_root() else { return };
        self.start_diff(root, What::History(path, lines));
    }

    /// Reads the files or commits on a thread and opens the tab when they are there.
    fn start_diff(&mut self, root: PathBuf, what: What) {
        let here = self.buf().path.clone().filter(|_| self.buf().is_file());
        let line = self.cur().line;
        self.spawn(move || {
            let (files, commits) = match &what {
                What::Work(b) => (work_files(&root, b), vec![]),
                What::Commits(a, b) => (read_files(&root, &[a, b, "--"], false), vec![]),
                What::History(p, l) => (vec![], read_commits(&root, p, *l)),
            };
            Box::new(move |ed| {
                if files.is_empty() && commits.is_empty() {
                    return ed.say(if matches!(what, What::Work(_)) { "No changes" } else { "Nothing to show" });
                }
                ed.diff_tab(root, what, files, commits, here, line);
            })
        });
    }

    fn diff_tab(
        &mut self,
        root: PathBuf,
        what: What,
        files: Vec<DiffFile>,
        commits: Vec<Commit>,
        here: Option<PathBuf>,
        mut line: usize,
    ) {
        let left = self.review_left.take().filter(|l| l.what == what);
        self.leave_diff();
        self.load_why();
        self.load_review(&root);
        let history = matches!(what, What::History(..));
        let hash = |rev: &str| git::text(&root, &["rev-parse", rev]).ok().map(|s| s.trim().to_string());
        let tip = match &what {
            What::Commits(a, b) => hash(b).filter(|t| one_commit(a, b) || hash("HEAD").as_ref() != Some(t)),
            _ => None,
        };
        let empty = |ed: &mut Editor| ed.add_buffer(|id| Buffer::new(id, Role::Scratch, "", ""));
        let (a, b) = (empty(self), empty(self));
        let panel_buf = self.files_buffer(history);
        let wins = [self.add_window(a), self.add_window(b)];
        let panel = self.add_window(panel_buf);
        for (i, w) in wins.into_iter().enumerate() {
            if let Some(w) = self.wins.get_mut(&w) {
                w.side = Some(i);
                w.wrap = false;
            }
        }
        let wide = self.files_width();
        if let Some(w) = self.wins.get_mut(&panel) {
            w.wrap = false;
            w.fixed = (!history).then_some(wide);
        }
        let pair = Node::Split { across: true, parts: vec![(Node::Leaf(wins[0]), 1.0), (Node::Leaf(wins[1]), 1.0)] };
        let root_node = if history {
            Node::Split { across: false, parts: vec![(pair, 2.0), (Node::Leaf(panel), 1.0)] }
        } else {
            let mut parts = vec![(Node::Leaf(panel), 1.0)];
            if let Node::Split { parts: p, .. } = pair {
                parts.extend(p);
            }
            Node::Split { across: true, parts }
        };
        let mut tab = Tab::new(root_node, if history { panel } else { wins[1] });
        tab.prev = wins[1];
        let find = |p: &Path| files.iter().position(|f| p.strip_prefix(&root).is_ok_and(|p| f.path == p));
        let mut first = here.as_deref().and_then(find);
        // The review goes on where it stopped, unless another changed file was opened since.
        let back = left.filter(|l| first.is_none() || l.here == here).and_then(|l| Some((find(&l.path)?, l.line)));
        if let Some((i, l)) = back {
            (first, line) = (Some(i), l);
        }
        let at = if history { Some((Some(0), 0)) } else { Some((None, first.unwrap_or(0))) };
        tab.diff = Some(DiffView {
            root,
            what,
            files,
            commits,
            entries: vec![],
            at,
            tree: true,
            panel_buf,
            shown: vec![],
            tip,
            read: Some(Instant::now()),
            comments: vec![],
            wins,
            rows: vec![],
            top: 0,
            hunks: vec![],
            notes: HashMap::new(),
            seen: None,
            open: HashSet::new(),
            all: false,
            folds: 0,
            shut: HashSet::new(),
        });
        let i = self.tab + 1;
        self.tabs.insert(i, tab);
        self.go_tab(i);
        self.fill_files();
        self.show_diff_file();
        if first.is_some() {
            // The same line as in the file, when it is part of the diff.
            let w = self.tabs[self.tab].diff.as_ref().map(|d| d.wins[1]);
            let near = self.diff().is_some_and(|d| d.hunks.iter().any(|h| h.new.contains(&line)));
            if let Some(w) = w.filter(|_| near || back.is_some()) {
                self.go_line(w, line);
                self.scroll_diff();
                self.put_diff_line('z');
            }
        }
    }

    /// Writes the panel with the files or the commits.
    pub fn fill_files(&mut self) {
        let th = self.theme;
        let Some(d) = self.diff() else { return };
        let mut shown: Vec<panel::Row> = Vec::new();
        let mut entries: Vec<Entry> = Vec::new();
        let mut add = |r: panel::Row, e: Entry| {
            shown.push(r);
            entries.push(e);
        };
        let title = |name: String| panel::Row { name, colour: th.text, strong: true, ..Default::default() };
        let read = |c: Option<usize>, f: &DiffFile| self.is_reviewed(&d.root, &f.path, d.commit(c).as_deref());
        let file_row = |f: &DiffFile, at: (Option<usize>, usize), depth: usize, dir: bool| {
            let name = f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let read = read(at.0, f);
            let (letter, colour) = match f.status {
                '?' | 'A' => ("A", th.foam),
                'D' => ("D", th.love),
                'U' => ("U", th.love),
                'R' | 'C' => ("R", th.iris),
                _ => ("", th.text),
            };
            let said = self.review.comments.iter().filter(|c| Path::new(&c.path) == f.path).count();
            let mut right = Vec::new();
            if said > 0 {
                right.push((format!("\u{f075} {said}"), th.iris));
            }
            if f.counts.0 > 0 {
                right.push((format!("+{}", f.counts.0), th.foam));
            }
            if f.counts.1 > 0 {
                right.push((format!("-{}", f.counts.1), th.love));
            }
            if !letter.is_empty() {
                right.push((letter.into(), colour));
            }
            if read {
                right = vec![("\u{f00c}".into(), th.foam)];
            }
            let icon = crate::icons::file_icon(&name).unwrap_or(("\u{f15b}", th.muted));
            panel::Row {
                depth,
                icon: Some(if read { (icon.0, th.muted) } else { icon }),
                name,
                colour: if read { th.muted } else { colour },
                strong: d.at == Some(at),
                note: f.path.parent().filter(|_| dir).map(|p| p.display().to_string()).unwrap_or_default(),
                right,
                ..Default::default()
            }
        };
        if matches!(d.what, What::History(..)) {
            add(title(d.name()), Entry::Text);
            for (i, c) in d.commits.iter().enumerate() {
                let refs = if c.refs.is_empty() { vec![] } else { vec![(c.refs.clone(), th.foam)] };
                let row = panel::Row {
                    open: (c.files.len() > 1).then_some(c.open),
                    hash: c.hash[..8].into(),
                    name: c.subject.clone(),
                    colour: th.text,
                    strong: d.at.is_some_and(|n| n.0 == Some(i)),
                    right: refs
                        .into_iter()
                        .chain([(format!("{}, {}", c.author, git::ago(c.time)), th.muted)])
                        .collect(),
                    ..Default::default()
                };
                add(row, Entry::Commit(i));
                for (j, f) in c.files.iter().enumerate().filter(|_| c.open) {
                    add(file_row(f, (Some(i), j), 1, true), Entry::File(Some(i), j));
                }
            }
        } else {
            let done = d.files.iter().filter(|f| read(None, f)).count();
            let count = match done {
                0 if d.files.len() == 1 => "1 file".into(),
                0 => format!("{} files", d.files.len()),
                n => format!("{n} of {} reviewed", d.files.len()),
            };
            add(panel::Row { right: vec![(count, th.subtle)], ..title(d.name()) }, Entry::Text);
            let both = d.files.iter().any(|f| f.staged);
            for staged in [false, true] {
                if both && d.files.iter().any(|f| f.staged == staged) {
                    let name = if staged { "Staged" } else { "Not staged" };
                    add(panel::Row { colour: th.subtle, ..title(name.into()) }, Entry::Text);
                }
                let own: Vec<_> = d.files.iter().enumerate().filter(|(_, f)| f.staged == staged).collect();
                if !d.tree {
                    own.into_iter().for_each(|(i, f)| add(file_row(f, (None, i), 0, true), Entry::File(None, i)));
                    continue;
                }
                let tree = tree_rows(&own, &d.shut);
                for (n, (depth, e, name)) in tree.iter().cloned().enumerate() {
                    if let Entry::File(_, i) = e {
                        add(file_row(&d.files[i], (None, i), depth, false), e);
                        continue;
                    }
                    let open = tree.get(n + 1).is_some_and(|r| r.0 > depth);
                    add(panel::Row { depth, open: Some(open), name, colour: th.subtle, ..Default::default() }, e);
                }
            }
        }
        let id = d.panel_buf;
        self.fill_panel(id, &shown);
        if let Some(d) = self.diff_mut() {
            (d.shown, d.entries) = (shown, entries);
        }
        self.file_cursor();
    }

    /// The file under review: the repository, the path in it and the commit it is from.
    pub fn reviewed_file(&self) -> Option<(PathBuf, PathBuf, Option<String>)> {
        if let Some(d) = self.diff() {
            let mut at = d.at?;
            if self.buf().role == Role::DiffFiles
                && let Some(Entry::File(c, i)) = d.entries.get(self.cur().line)
            {
                at = (*c, *i);
            }
            return Some((d.root.clone(), d.file_at(at)?.path.clone(), d.commit(at.0)));
        }
        let root = &self.repo.as_ref()?.root;
        let path = self.buf().path.as_deref().filter(|_| self.buf().is_file())?;
        Some((root.clone(), path.strip_prefix(root).ok()?.to_path_buf(), None))
    }

    /// Shows the next file that is not reviewed. False when there is none.
    pub fn next_to_review(&mut self) -> bool {
        let Some(d) = self.diff() else { return false };
        let all = d.places();
        let from = all.iter().position(|a| Some(*a) == d.at).unwrap_or(0);
        let todo = |a: &&(Option<usize>, usize)| {
            d.file_at(**a).is_some_and(|f| !self.is_reviewed(&d.root, &f.path, d.commit(a.0).as_deref()))
        };
        let Some(next) = all[from..].iter().chain(&all[..from]).find(todo).copied() else { return false };
        if let Some(d) = self.diff_mut() {
            d.at = Some(next);
        }
        self.show_diff_file();
        true
    }

    /// The text that a comment on these lines is about: the repository, the path, the buffer and the lines.
    pub fn comment_lines(&self, lines: Option<(usize, usize)>) -> Option<(PathBuf, PathBuf, BufId, usize, usize)> {
        let (a, b) = lines.unwrap_or((self.cur().line, self.cur().line));
        if self.diff().is_some() && self.win().side.is_none() {
            return None;
        }
        let (root, path, _) = self.reviewed_file()?;
        let (Some(d), Some(0)) = (self.diff(), self.win().side) else {
            return Some((root, path, self.buf_id(), a, b));
        };
        // A comment on an old line goes to the new line next to it.
        let near = |l| d.line_at(1, d.row_of(0, l));
        Some((root, path, self.wins[&d.wins[1]].buf, near(a), near(b).max(near(a))))
    }

    /// Puts the cursor of the panel on the file that shows.
    fn file_cursor(&mut self) {
        let Some(d) = self.diff() else { return };
        let Some((c, i)) = d.at else { return };
        let hit = d.entries.iter().position(|e| *e == Entry::File(c, i));
        let line = hit.or_else(|| d.entries.iter().position(|e| Some(*e) == c.map(Entry::Commit))).unwrap_or(0);
        let id = d.panel_buf;
        for w in self.wins.values_mut().filter(|w| w.buf == id) {
            w.cur = pos(line, 0);
            let h = w.rect.h.max(1);
            if line < w.top || line >= w.top + h {
                w.top = line.saturating_sub(h / 2);
            }
        }
    }

    /// Loads both sides of the current file.
    fn show_diff_file(&mut self) {
        let Some(d) = self.diff_mut() else { return };
        let Some(f) = d.file().cloned() else { return };
        d.shut.retain(|s| !f.path.starts_with(s));
        let (root, wins, what, at) = (d.root.clone(), d.wins, d.what.clone(), d.at);
        let full = root.join(&f.path);
        let before = root.join(f.from.as_ref().unwrap_or(&f.path));
        let commit = at.and_then(|a| a.0).map(|c| d.commits[c].hash.clone());
        // An empty name is the index.
        let (old, new) = match (&what, commit) {
            (_, Some(h)) => (Some(format!("{h}^")), Some(h)),
            (What::Commits(a, b), _) => (Some(a.clone()), d.tip.as_ref().map(|_| b.clone())),
            (What::Work(None), _) if f.staged => (Some("HEAD".into()), Some(String::new())),
            (What::Work(b), _) => (Some(b.clone().unwrap_or_default()), None),
            _ => (None, None),
        };
        let gone = matches!(f.status, 'D');
        let fresh = matches!(f.status, 'A' | '?');
        let old_text = old.as_ref().filter(|_| !fresh).and_then(|r| git::show(&before, r)).unwrap_or_default();
        let left = self.side_buffer(&full, old.as_deref().unwrap_or(""), &old_text);
        let new_text = new.as_ref().filter(|_| !gone).and_then(|r| git::show(&full, r));
        let current = match &new {
            Some(_) => new_text.is_some() && new_text == std::fs::read_to_string(&full).ok(),
            None => !gone && full.is_file(),
        };
        let right = if current {
            let Some(id) = self.load(&full) else { return };
            self.lsp_open(id);
            id
        } else {
            self.side_buffer(&full, new.as_deref().unwrap_or(""), &new_text.unwrap_or_default())
        };
        for (w, b) in wins.into_iter().zip([left, right]) {
            let Some(x) = self.wins.get_mut(&w) else { continue };
            // A new or a deleted file has one side only, so that side gets the room.
            x.fixed = if (fresh && w == wins[0]) || (gone && w == wins[1]) { Some(3) } else { None };
            let was = std::mem::replace(&mut x.buf, b);
            (x.cur, x.top, x.left, x.want) = (pos(0, 0), 0, 0, 0);
            x.jumps.clear();
            x.jump_at = 0;
            let used = self.wins.values().any(|w| w.buf == was);
            if !used && self.bufs.get(&was).is_some_and(|b| !b.is_file()) {
                self.bufs.remove(&was);
            }
        }
        if let Some(d) = self.diff_mut() {
            d.seen = None;
            d.top = 0;
            d.open.clear();
        }
        self.layout();
        self.settle_diff();
        self.fill_files();
        // To the first change.
        if let Some((line, side)) = self.diff().and_then(|d| {
            let r = *d.starts().first()?;
            let side = if d.rows[r].line(1).is_some() { 1 } else { 0 };
            Some((d.line_at(side, r), side))
        }) {
            if self.win().side.is_some() && !gone {
                self.focus(wins[side.max(1)]);
            }
            self.go_line(wins[side], line);
            let row = self.diff().map_or(0, |d| d.row_of(side, line));
            let other = self.diff().map_or(0, |d| d.line_at(1 - side, row));
            self.go_line(wins[1 - side], other);
            self.scroll_diff();
        }
    }

    fn side_buffer(&mut self, path: &Path, rev: &str, text: &str) -> BufId {
        let rev = match rev {
            "" => "index".to_string(),
            r => short(r.trim_end_matches('^')).to_string() + if r.ends_with('^') { "^" } else { "" },
        };
        let title = format!("{} ({rev})", self.short_path(path));
        let id = self.add_buffer(|id| Buffer::new(id, Role::Scratch, &title, text));
        if let Some(b) = self.bufs.get_mut(&id) {
            b.kind = crate::syntax::detect(Some(path), b.text.line(0));
        }
        self.start_syntax(id);
        id
    }

    /// Finds the rows again when a side, the notes or the folds changed.
    pub fn settle_diff(&mut self) {
        let Some(d) = self.diff() else { return };
        let [a, b] = d.wins;
        let (Some(a), Some(b)) = (self.wins.get(&a), self.wins.get(&b)) else {
            // One side is closed: the rest is a plain tab.
            self.tabs[self.tab].diff = None;
            for w in self.tabs[self.tab].windows() {
                if let Some(w) = self.wins.get_mut(&w) {
                    w.side = None;
                }
            }
            return;
        };
        let (a, b) = (&self.bufs[&a.buf], &self.bufs[&b.buf]);
        let why = self.why.version * 2 + self.why.hidden as u64;
        let width = self.wins[&d.wins[1]].rect.w;
        let now = (a.id, a.version, b.id, b.version, (why, self.review.version, d.folds), width);
        if d.seen == Some(now) {
            return;
        }
        // An empty side has no lines, not one empty line.
        let lines =
            |b: &Buffer| if b.text.len() == 1 && b.text.line(0).is_empty() { vec![] } else { b.text.lines.clone() };
        let (old, new) = (lines(a), lines(b));
        let hunks = git::diff(&old, &new);
        let path = d.file().map(|f| f.path.display().to_string()).unwrap_or_default();
        let notes = self.why_notes(&path, &old, &new, &hunks);
        let heights = notes.iter().map(|(i, v)| (*i, note_rows(v, width).len())).collect();
        let mut r = rows(&old, &new, &hunks, |l| d.all || d.open.contains(&l), &heights);
        let mut comments = Vec::new();
        for (line, c) in self.comments_on(b.id, &d.root.join(&path)) {
            let text = crate::why::wrap(&c.text, width.saturating_sub(12));
            let after = r.iter().position(|x| match x {
                Row::Fold { new, .. } => new.contains(&line),
                x => x.line(1) == Some(line),
            });
            let at = after.map_or(r.len(), |i| i + 1);
            let first = comments.len();
            comments.extend(text);
            r.splice(at..at, (first..comments.len()).map(Row::Comment));
        }
        if let Some(d) = self.diff_mut() {
            (d.rows, d.hunks, d.notes, d.comments, d.seen) = (r, hunks, notes, comments, Some(now));
            d.top = d.top.min(d.rows.len().saturating_sub(1));
        }
    }

    /// Keeps the cursor in view and the other side at the same row.
    pub fn scroll_diff(&mut self) {
        self.settle_diff();
        let Some(side) = self.win().side else { return };
        let line = self.cur().line;
        let Some(d) = self.diff() else { return };
        let mut row = d.row_of(side, line);
        if let Some(Row::Fold { old, new }) = d.rows.get(row)
            && line != (if side == 0 { old } else { new }).start
        {
            // A jump into a fold opens it.
            let at = old.start;
            if let Some(d) = self.diff_mut() {
                d.open.insert(at);
                d.folds += 1;
            }
            self.settle_diff();
        }
        let Some(d) = self.diff() else { return };
        row = d.row_of(side, line);
        let h = self.win().rect.h;
        let so = self.settings.scroll_off.min(h.saturating_sub(1) / 2);
        let max = d.rows.len().saturating_sub(1);
        let low = (row + so + 1).min(max + 1).saturating_sub(h);
        let mut high = row.saturating_sub(so);
        // The note of a hunk stays in view with its first line.
        while high > 0 && matches!(d.rows.get(high - 1), Some(Row::Note { .. })) {
            high -= 1;
        }
        let top = d.top.min(high).max(low.min(row));
        let other = d.wins[1 - side];
        let to = d.line_at(1 - side, row);
        let left = {
            let w = self.win();
            let vis = crate::text::to_vis(self.line(), w.cur.col, self.buf().width_of_tab());
            let tw = self.text_width(w);
            if vis < w.left {
                vis.saturating_sub(tw / 2)
            } else if vis >= w.left + tw {
                vis + 1 - tw / 2
            } else {
                w.left
            }
        };
        self.win_mut().left = left;
        if let Some(d) = self.diff_mut() {
            d.top = top;
        }
        if let Some(w) = self.wins.get_mut(&other) {
            w.cur = pos(to, 0);
            w.left = left;
        }
    }

    pub fn put_diff_line(&mut self, place: char) {
        let Some(side) = self.win().side else { return };
        let (line, h) = (self.cur().line, self.win().rect.h);
        if let Some(d) = self.diff_mut() {
            let row = d.row_of(side, line);
            d.top = match place {
                't' => row,
                'b' => (row + 1).saturating_sub(h),
                _ => row.saturating_sub(h / 2),
            };
        }
    }

    pub fn scroll_diff_by(&mut self, id: WinId, by: isize) {
        let Some(side) = self.wins[&id].side else { return };
        let (line, h) = (self.wins[&id].cur.line, self.wins[&id].rect.h);
        let so = self.settings.scroll_off.min(h.saturating_sub(1) / 2);
        let Some(d) = self.diff_mut() else { return };
        let last = d.rows.len().saturating_sub(1);
        d.top = d.top.saturating_add_signed(by).min(last);
        let row = d.row_of(side, line);
        let low = if d.top == 0 { 0 } else { d.top + so };
        let high = if d.top + h > last { last } else { d.top + h - 1 - so };
        let to = row.clamp(low.min(high), high.max(low.min(high)));
        if to != row {
            let line = d.line_at(side, to);
            self.go_line(id, line);
        }
    }

    /// The line `n` rows away. A fold is one row, and rows without text on this side do not count.
    pub fn diff_step(&self, line: usize, down: bool, n: usize) -> Option<usize> {
        let d = self.diff()?;
        let side = self.win().side?;
        let row = d.row_of(side, line);
        let real = |i: &usize| d.rows[*i].line(side).is_some();
        let hit = if down {
            let v: Vec<usize> = (row + 1..d.rows.len()).filter(real).take(n).collect();
            v.last().copied()
        } else {
            let v: Vec<usize> = (0..row).rev().filter(real).take(n).collect();
            v.last().copied()
        };
        d.rows[hit?].line(side)
    }

    pub fn at_diff_cell(&self, id: WinId, x: usize, y: usize) -> Pos {
        let w = &self.wins[&id];
        let b = &self.bufs[&w.buf];
        let (Some(d), Some(side)) = (self.diff(), w.side) else { return w.cur };
        let line = d.line_at(side, d.top + y.saturating_sub(w.rect.y));
        let vis = w.left + x.saturating_sub(w.rect.x + crate::window::gutter(b));
        pos(line, crate::text::from_vis(b.text.line(line), vis, b.width_of_tab()))
    }

    // ---- hunks

    /// Replaces the merge conflict under the cursor with one of its sides.
    pub fn take_side(&mut self, side: char) {
        let line = self.cur().line;
        let all = self.buf().conflicts();
        let Some(c) = all.iter().find(|c| (c.start..=c.end).contains(&line)) else {
            return self.say("The cursor is in no merge conflict. ]x goes to the next one");
        };
        let parts = match side {
            'a' => vec![c.side('o'), c.side('t')],
            'n' => vec![],
            s => vec![c.side(s)],
        };
        if parts.contains(&None) {
            return self.say("This conflict does not show the base. Set merge.conflictStyle to diff3 in git for that");
        }
        let t = &self.buf().text;
        let new: Vec<String> = parts.into_iter().flatten().flat_map(|r| t.lines[r].to_vec()).collect();
        self.set_lines(c.start, c.end, &new);
        self.set_cur(crate::motion::line_start(&self.buf().text, c.start.min(self.buf().text.last())));
        self.say(match all.len() - 1 {
            0 => "No merge conflicts left".to_string(),
            n => format!("{n} merge conflicts left"),
        });
    }

    pub fn next_hunk(&mut self, fwd: bool, n: usize) -> Option<Pos> {
        let line = self.cur().line;
        if self.buf().role == Role::Tree {
            return self.tree_change(fwd).map(|l| pos(l, 0));
        }
        if let (Some(d), Some(side)) = (self.diff(), self.win().side) {
            let row = d.row_of(side, line);
            let v = d.starts();
            let hit = if fwd {
                v.iter().filter(|r| **r > row).nth(n - 1)
            } else {
                v.iter().rev().filter(|r| **r < row).nth(n - 1)
            };
            let hit = hit.map(|r| d.line_at(side, *r));
            if hit.is_none() {
                self.say(if fwd { "This is the last change" } else { "This is the first change" });
            }
            return hit.map(|l| pos(l, 0));
        }
        let last = self.buf().text.last();
        let v: Vec<usize> = self
            .buf()
            .hunks
            .iter()
            .map(|h| if h.new.is_empty() { h.new.start.max(1) - 1 } else { h.new.start }.min(last))
            .collect();
        if v.is_empty() {
            self.say("No git changes in this file");
            return None;
        }
        let len = v.len();
        let i = if fwd {
            (v.iter().position(|l| *l > line).unwrap_or(len) + n - 1) % len
        } else {
            let before = v.iter().rposition(|l| *l < line).unwrap_or(len - 1);
            (before + len - (n - 1) % len) % len
        };
        self.say(format!("Change {} of {len}", i + 1));
        let s = self.buf().text.line(v[i]);
        Some(pos(v[i], first_nonblank(s)))
    }

    fn picked_hunks(&self, lines: Option<(usize, usize)>) -> Vec<Hunk> {
        let here = self.cur().line;
        let v = &self.buf().hunks;
        match lines {
            Some((a, b)) => v.iter().filter_map(|h| git::part(h, a, b)).collect(),
            None => v.iter().filter(|h| crate::normal::hunk_at(h, here)).cloned().collect(),
        }
    }

    pub fn stage_hunk(&mut self, lines: Option<(usize, usize)>) {
        let staged = self.diff().and_then(|d| d.file()).is_some_and(|f| f.staged);
        if self.win().side.is_some() && !self.buf().is_file() {
            return self.say(if staged {
                "This is staged already"
            } else {
                "Stage from the new side of the work tree"
            });
        }
        let b = self.buf();
        let Some(path) = b.path.clone() else { return };
        let Some(base) = b.base.clone() else {
            return self.say("git does not know this file yet. Stage it with s in the diff files");
        };
        let hunks = self.picked_hunks(lines);
        if hunks.is_empty() {
            return self.say("No git change here");
        }
        match git::stage(&path, &base, &self.buf().text.lines, &hunks) {
            Ok(()) => {
                self.say("Staged");
                let id = self.buf_id();
                self.refresh_base(id);
                self.refresh_diff();
                self.refresh_repo();
            }
            Err(e) => self.error(e),
        }
    }

    /// Puts the text of the index back.
    pub fn reset_hunk(&mut self, lines: Option<(usize, usize)>) {
        let Some(base) = self.buf().base.clone() else { return self.say("git does not know this file yet") };
        let hunks = self.picked_hunks(lines);
        if hunks.is_empty() {
            return self.say("No git change here");
        }
        let id = self.buf_id();
        for h in hunks.iter().rev() {
            if let Some(b) = self.bufs.get_mut(&id) {
                let e = b.replace_lines(h.new.start, h.new.end, &base[h.old.clone()]);
                self.moved(id, &e);
            }
        }
        self.fix_cursors();
        let line = hunks[0].new.start.min(self.buf().text.last());
        self.set_cur(crate::motion::line_start(&self.buf().text, line));
    }

    // ---- blame

    pub fn ask_blame(&mut self) {
        let b = self.buf();
        let line = self.cur().line;
        let key = (b.id, line, b.version);
        let (path, text) = (b.path.clone().filter(|_| b.is_file()), b.text.text());
        self.blame_asked = Some(key);
        let Some(path) = path else { return };
        self.spawn(move || {
            let hit = git::blame(&path, &text, Some(line..line + 1)).ok().and_then(|v| v.into_iter().next());
            Box::new(move |ed| {
                let s = match hit {
                    Some(b) if b.committed() => format!("{}, {} · {}", b.author, git::ago(b.time), b.summary),
                    Some(_) => "You, not committed yet".into(),
                    None => return,
                };
                ed.blame = Some((key, s));
                ed.dirty = true;
            })
        });
    }

    /// The commit that last changed the line, with its message.
    pub fn blame_popup(&mut self) {
        let b = self.buf();
        let line = self.cur().line;
        let Some(path) = b.path.clone().filter(|_| b.is_file()) else { return };
        let done = git::blame(&path, &b.text.text(), Some(line..line + 1));
        let hit = match done {
            Ok(v) => v.into_iter().next(),
            Err(e) => return self.error(e),
        };
        let Some(b) = hit else { return };
        if !b.committed() {
            return self.say("This line is not committed yet");
        }
        self.show_commit(&b.hash, path.parent().unwrap_or(&path));
    }

    fn show_commit(&mut self, hash: &str, dir: &Path) {
        let format = "--format=%h  %an  %ad%n%n%B";
        let text = git::text(dir, &["show", "-s", "--date=format:%d.%m.%Y %H:%M", format, hash]).unwrap_or_default();
        let th = self.theme;
        let mut lines: Vec<(String, Style)> =
            text.trim_end().lines().map(|l| (l.to_string(), Style::fg(th.text))).collect();
        if let Some(l) = lines.first_mut() {
            l.1 = Style::fg(th.gold);
        }
        self.float = Some(Float { title: "Commit".into(), lines, markdown: false, top: 0 });
    }

    /// Shows who changed each line, left of the text.
    pub fn toggle_blame_file(&mut self) {
        let id = self.buf_id();
        if self.buf_mut().blame.take().is_none() {
            self.blame_file(id);
        }
    }

    pub fn blame_file(&mut self, id: BufId) {
        let Some(b) = self.bufs.get(&id) else { return };
        let Some(path) = b.path.clone().filter(|_| b.is_file()) else { return };
        let (text, version) = (b.text.text(), b.version);
        self.spawn(move || {
            let done = git::blame(&path, &text, None);
            Box::new(move |ed| match (done, ed.bufs.get_mut(&id)) {
                (Ok(v), Some(b)) => {
                    b.blame = Some((version, v));
                    ed.dirty = true;
                }
                (Err(e), _) => ed.error(e),
                _ => {}
            })
        });
    }

    // ---- keys

    /// Reads the files of the diff again and keeps the current one.
    pub fn refresh_diff(&mut self) {
        self.read_diff(false);
    }

    /// Follows the files while an agent changes them.
    pub fn watch_diff(&mut self) {
        if self.diff().and_then(|d| d.read).is_some_and(|t| t.elapsed().as_secs() >= 2) {
            self.read_diff(true);
        }
    }

    /// `quiet`: nothing happens when the files are the same as before.
    fn read_diff(&mut self, quiet: bool) {
        let Some(d) = self.diff_mut() else { return };
        let (root, what) = (d.root.clone(), d.what.clone());
        let What::Work(base) = what.clone() else { return };
        d.read = None;
        self.spawn(move || {
            let files = work_files(&root, &base);
            Box::new(move |ed| {
                if let Some(d) = ed.tabs.iter_mut().filter_map(|t| t.diff.as_mut()).find(|d| d.what == what) {
                    d.read = Some(Instant::now());
                }
                if quiet && ed.diff().is_some_and(|d| d.files == files) {
                    return;
                }
                let place = ed.cur();
                let old = ed.diff().filter(|d| d.what == what).and_then(|d| d.file().cloned());
                let Some(d) = ed.diff_mut().filter(|d| d.what == what) else { return };
                let find = |o: &DiffFile| files.iter().position(|f| f.path == o.path && f.staged == o.staged);
                let same = old.as_ref().and_then(find);
                let at = d.at.map_or(0, |a| a.1);
                let next = d.files.iter().skip(at).find_map(find);
                let near = next.unwrap_or(at.min(files.len().saturating_sub(1)));
                d.files = files;
                d.at = (!d.files.is_empty()).then_some((None, same.unwrap_or(near)));
                if ed.diff().is_some_and(|d| d.files.is_empty()) {
                    ed.say("No changes left");
                    return ed.leave_diff();
                }
                if same.is_some() {
                    ed.fill_files();
                    ed.reload_old_side();
                    if quiet {
                        ed.win_mut().cur = place;
                        ed.fix_cursors();
                    }
                } else {
                    ed.show_diff_file();
                }
            })
        });
    }

    /// The index changed: the old side shows it.
    fn reload_old_side(&mut self) {
        let Some(d) = self.diff() else { return };
        let Some(f) = d.file().filter(|f| !matches!(f.status, 'A' | '?')) else { return };
        let What::Work(base) = &d.what else { return };
        let rev = if f.staged { "HEAD".to_string() } else { base.clone().unwrap_or_default() };
        let path = d.root.join(f.from.as_ref().unwrap_or(&f.path));
        let (staged, full, wins) = (f.staged, d.root.join(&f.path), d.wins);
        let mut fresh = vec![(wins[0], git::show(&path, &rev))];
        if staged {
            fresh.push((wins[1], git::show(&full, "")));
        }
        for (w, text) in fresh {
            let id = self.wins[&w].buf;
            if let (Some(t), Some(b)) = (text, self.bufs.get_mut(&id))
                && !b.is_file()
                && b.text.text() != t
            {
                b.become_text(&git::to_lines(&t));
                b.commit();
            }
        }
        self.fix_cursors();
    }

    fn step_file(&mut self, fwd: bool) {
        let Some(d) = self.diff_mut() else { return };
        let all = d.places();
        if all.is_empty() {
            return;
        }
        let n = all.len();
        let i = all.iter().position(|a| Some(*a) == d.at).unwrap_or(0);
        d.at = Some(all[(i + if fwd { 1 } else { n - 1 }) % n]);
        self.show_diff_file();
    }

    /// Keys in the two sides of a diff.
    pub fn diff_key(&mut self, k: Key) -> bool {
        if self.win().side.is_none() || !matches!(self.mode, crate::editor::Mode::Normal) {
            return false;
        }
        match k.code {
            Code::Tab => self.step_file(true),
            Code::BackTab => self.step_file(false),
            _ => return false,
        }
        true
    }

    /// Goes to the panel with the files.
    pub fn focus_files(&mut self) -> bool {
        let Some(w) = self.panel_window(Role::DiffFiles) else { return false };
        self.focus(w);
        true
    }

    /// Hides the panel, or brings it back.
    pub fn toggle_files(&mut self) {
        let Some(d) = self.diff() else { return };
        let history = matches!(d.what, What::History(..));
        if let Some(w) = self.panel_window(Role::DiffFiles) {
            if self.win_id() == w {
                let to = self.tabs[self.tab].diff.as_ref().map(|d| d.wins[1]);
                to.into_iter().for_each(|t| self.focus(t));
            }
            return self.close_window(w);
        }
        let buf = self.files_buffer(history);
        let w = self.add_window(buf);
        let wide = self.files_width();
        if let Some(w) = self.wins.get_mut(&w) {
            w.wrap = false;
            w.fixed = (!history).then_some(wide);
        }
        self.dock(w, !history);
        if let Some(d) = self.diff_mut() {
            d.panel_buf = buf;
        }
        self.fill_files();
    }

    fn files_buffer(&mut self, history: bool) -> BufId {
        self.add_buffer(|id| Buffer::new(id, Role::DiffFiles, if history { "Commits" } else { "Changed files" }, ""))
    }

    /// The list of files leaves most of a small window to the text.
    fn files_width(&self) -> usize {
        (self.size.0 / 5).clamp(24, 40)
    }

    /// Goes to the review, or back to the files.
    pub fn toggle_diff(&mut self) {
        if self.diff().is_some() { self.leave_diff() } else { self.open_diff("") }
    }

    /// Goes back to the files and keeps the place in the review for the next time.
    pub fn leave_diff(&mut self) {
        let Some(d) = self.diff() else { return };
        let path = d.file().map(|f| d.root.join(&f.path));
        let what = d.what.clone();
        let line = self.wins.get(&d.wins[1]).map_or(0, |w| w.cur.line);
        self.autosave(self.buf_id());
        if self.tabs.len() == 1 {
            let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
            let w = self.add_window(b);
            self.tabs.push(Tab::new(Node::Leaf(w), w));
        }
        self.close_tab(self.tab);
        let here = self.buf().path.clone().filter(|_| self.buf().is_file());
        self.review_left = path.map(|path| Left { what, here, path, line });
        self.refresh_repo();
    }

    /// Opens the file of the diff outside of it.
    pub fn open_diff_file(&mut self) {
        let Some(d) = self.diff() else { return };
        let Some(path) = d.file().map(|f| d.root.join(&f.path)) else { return };
        let line = self.wins[&d.wins[1]].cur.line;
        if !path.is_file() {
            return self.error("The file is not there any more".into());
        }
        self.leave_diff();
        if self.open(&path) {
            let b = self.buf_id();
            self.go(b, pos(line, 0));
            self.center();
        }
    }

    pub fn files_key(&mut self, k: Key) -> bool {
        if !matches!(self.mode, crate::editor::Mode::Normal) {
            return false;
        }
        let line = self.cur().line;
        let Some(d) = self.diff() else { return false };
        let entry = d.entries.get(line).copied().unwrap_or(Entry::Text);
        let root = d.root.clone();
        let file = match entry {
            Entry::File(None, i) => d.files.get(i).cloned(),
            _ => None,
        };
        let hash = match entry {
            Entry::Commit(c) | Entry::File(Some(c), _) => d.commits.get(c).map(|c| c.hash.clone()),
            _ => None,
        };
        let work = d.what == What::Work(None);
        let picked: Vec<usize> = match entry {
            Entry::File(None, i) => vec![i],
            Entry::Dir(i, n) => {
                let dir: PathBuf = d.files[i].path.components().take(n).collect();
                let inside = |f: &DiffFile| f.staged == d.files[i].staged && f.path.starts_with(&dir);
                (0..d.files.len()).filter(|j| inside(&d.files[*j])).collect()
            }
            _ => vec![],
        };
        let git_do = |ed: &mut Editor, args: &[&str]| match git::run(&root, args) {
            Ok(_) => {
                for id in ed.bufs.values().filter(|b| b.is_file()).map(|b| b.id).collect::<Vec<_>>() {
                    ed.refresh_base(id);
                }
                ed.refresh_diff();
                ed.refresh_repo();
            }
            Err(e) => ed.error(e),
        };
        let c = match k.code {
            Code::Tab => '\t',
            Code::BackTab => '\u{b}',
            Code::Enter => '\n',
            _ => match k.char() {
                Some(c) => c,
                None => return false,
            },
        };
        match (c, entry) {
            ('\t', _) => self.step_file(true),
            ('\u{b}', _) => self.step_file(false),
            ('\n' | 'o' | 'l', Entry::File(c, i)) => {
                if let Some(d) = self.diff_mut() {
                    d.at = Some((c, i));
                }
                self.show_diff_file();
                let to = self.diff().map(|d| d.wins[1]);
                if c.is_none() || !k.char().is_some_and(|c| c == 'o') {
                    to.into_iter().for_each(|w| self.focus(w));
                }
            }
            ('\n' | 'o' | 'l', Entry::Dir(i, n)) => {
                let Some(d) = self.diff_mut() else { return true };
                let dir: PathBuf = d.files[i].path.components().take(n).collect();
                if !d.shut.remove(&dir) {
                    d.shut.insert(dir);
                }
                self.fill_files();
                self.win_mut().cur = pos(line, 0);
            }
            ('\n' | 'o' | 'l', Entry::Commit(c)) => {
                let Some(d) = self.diff_mut() else { return true };
                if d.commits[c].files.len() > 1 {
                    d.commits[c].open = !d.commits[c].open;
                }
                if !d.commits[c].files.is_empty() && d.at.is_none_or(|a| a.0 != Some(c)) {
                    d.at = Some((Some(c), 0));
                    self.show_diff_file();
                } else {
                    self.fill_files();
                }
                self.win_mut().cur = pos(line, 0);
            }
            ('-' | 's', _) if work && !picked.is_empty() => {
                let Some(d) = self.diff_mut() else { return true };
                let staged = d.files[picked[0]].staged;
                let paths: Vec<String> = picked
                    .iter()
                    .map(|i| &d.files[*i])
                    .flat_map(|f| [Some(&f.path), f.from.as_ref().filter(|_| staged)])
                    .flatten()
                    .map(|p| p.display().to_string())
                    .collect();
                let mut args = if staged { vec!["reset", "-q", "--"] } else { vec!["add", "-A", "--"] };
                args.extend(paths.iter().map(String::as_str));
                git_do(self, &args);
            }
            ('S', _) if work => git_do(self, &["add", "-A"]),
            ('U', _) if work => git_do(self, &["reset", "-q"]),
            ('X', _) if work && file.is_some() => {
                let Some(f) = file else { return true };
                let name = f.path.display().to_string();
                if f.staged {
                    self.say("Unstage it first with -");
                    return true;
                }
                let full = root.join(&f.path);
                self.ask(format!("Drop all changes in {name}?"), &[('y', "Drop"), ('n', "Keep")], move |ed, c| {
                    if c != 'y' {
                        return;
                    }
                    // git keeps the dropped text, so it can come back.
                    let kept = git::text(&root, &["hash-object", "-w", "--", &name]).unwrap_or_default();
                    let done = if f.status == '?' {
                        crate::tree::trash(&full)
                    } else {
                        git::run(&root, &["checkout", "-q", "--", &name]).map(drop)
                    };
                    match done {
                        Ok(()) => {
                            ed.check_disk();
                            let kept = kept.trim();
                            if !kept.is_empty() && f.status != '?' {
                                ed.say(format!("Dropped. git show {} has the old text", &kept[..10]));
                            }
                        }
                        Err(e) => ed.error(e),
                    }
                    ed.refresh_diff();
                });
            }
            ('L', _) if hash.is_some() => {
                if let Some(h) = hash {
                    self.show_commit(&h, &root);
                }
            }
            ('y', _) if hash.is_some() => {
                let text = hash.unwrap_or_default();
                self.say(format!("Copied {text}"));
                self.regs.yank(None, crate::register::Reg { text, shape: crate::register::Shape::Chars });
            }
            ('i', _) => {
                if let Some(d) = self.diff_mut() {
                    d.tree = !d.tree;
                }
                self.fill_files();
            }
            ('R', _) => self.refresh_diff(),
            ('q', _) => self.leave_diff(),
            _ => return false,
        }
        true
    }

    /// Opens and closes folds: in a diff the parts without changes, in the history the commits.
    pub fn fold_diff(&mut self, c: char) {
        let (line, side) = (self.cur().line, self.win().side);
        let Some(d) = self.diff_mut() else { return };
        let Some(side) = side else {
            let at = d.entries.get(line).copied();
            match (c, at) {
                ('R' | 'M', _) => d.commits.iter_mut().for_each(|x| x.open = c == 'R'),
                (_, Some(Entry::Commit(i) | Entry::File(Some(i), _))) => {
                    let x = &mut d.commits[i];
                    x.open = if c == 'a' { !x.open } else { c == 'o' };
                }
                _ => {}
            }
            return self.fill_files();
        };
        let row = d.row_of(side, line);
        let shut = match d.rows.get(row) {
            Some(Row::Fold { old, .. }) => Some(old.start),
            _ => None,
        };
        match c {
            'R' => d.all = true,
            'M' => {
                d.all = false;
                d.open.clear();
            }
            _ if shut.is_some() && c != 'c' => d.open.extend(shut),
            'c' | 'a' => {
                // The open part around the cursor closes, when the cursor is far from a change.
                let old = d.line_at(0, row);
                let hit = d.open.iter().copied().filter(|s| *s <= old).max();
                let near = hit.filter(|s| !d.hunks.iter().any(|h| h.old.start > *s && h.old.start <= old));
                if let Some(s) = near {
                    d.open.remove(&s);
                    d.folds += 1;
                    self.settle_diff();
                    if let Some(d) = self.diff() {
                        let r = d.row_of(0, s);
                        let line = d.line_at(side, r);
                        self.set_cur(pos(line, 0));
                    }
                    return self.scroll_diff();
                }
            }
            _ => {}
        }
        d.folds += 1;
        self.settle_diff();
        self.scroll_diff();
    }
}

/// The notes of a hunk as lines of text.
pub fn note_rows(notes: &[Note], width: usize) -> Vec<String> {
    notes.iter().flat_map(|n| crate::why::wrap(&n.text, width.saturating_sub(12))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_files_make_a_tree() {
        let mut files =
            name_status("M\0b.rs\0M\0src/z.rs\0M\0src/a/deep/x.rs\0M\0src/a/deep/Y.rs\0M\0docs/in/n.md\0", false);
        files.sort_by(tree_order);
        let rows = |shut: &[&str]| {
            let all: Vec<_> = files.iter().enumerate().collect();
            let name = |e: Entry, dir: String| match e {
                Entry::File(_, i) => files[i].path.file_name().unwrap().to_string_lossy().into_owned(),
                _ => dir + "/",
            };
            let shut = shut.iter().map(PathBuf::from).collect();
            let rows = tree_rows(&all, &shut).into_iter().map(|(d, e, n)| "  ".repeat(d) + &name(e, n));
            rows.collect::<Vec<_>>().join("\n")
        };
        assert_eq!(rows(&[]), "docs/in/\n  n.md\nsrc/\n  a/deep/\n    x.rs\n    Y.rs\n  z.rs\nb.rs");
        assert_eq!(rows(&["docs/in", "src/a/deep"]), "docs/in/\nsrc/\n  a/deep/\n  z.rs\nb.rs");
    }

    #[test]
    fn window_keys_go_past_the_empty_side() {
        let (to, _rx) = std::sync::mpsc::channel();
        let tx = crate::editor::Tx { to, window: Default::default() };
        let root = std::env::temp_dir().join("nib-no-such-repo");
        let mut ed = Editor::new((120, 20), Default::default(), root.clone(), tx);
        let files = name_status("A\0a_new\0D\0b_deleted\0M\0c_changed\0", false);
        ed.diff_tab(root, What::Work(None), files, vec![], None, 0);
        let sides = |ed: &mut Editor, keys: &str| -> Vec<Option<usize>> {
            let press = |k| {
                ed.key(k);
                ed.win().side
            };
            crate::key::parse_keys(keys).into_iter().map(press).collect()
        };
        assert_eq!(sides(&mut ed, "<C-h><C-l>"), [None, Some(1)]);
        ed.step_file(true);
        ed.focus_files();
        assert_eq!(sides(&mut ed, "<C-l><C-l><C-h>"), [Some(0), Some(0), None]);
        ed.step_file(true);
        assert_eq!(sides(&mut ed, "<C-l><C-l><C-h><C-h>"), [Some(0), Some(1), Some(0), None]);
    }

    #[test]
    fn the_new_side_can_be_edited_when_it_is_the_current_file() {
        let root = std::env::temp_dir().join(format!("nib-edit-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &str| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false"];
            git::run(&root, &who.into_iter().chain(args.split(' ')).collect::<Vec<_>>()).unwrap();
        };
        let write = |text: &str| std::fs::write(root.join("a"), text).unwrap();
        git("init -q");
        for text in ["one\n", "two\n", "three\n"] {
            write(text);
            git("add a");
            git("commit -qm x");
        }
        let (to, _rx) = std::sync::mpsc::channel();
        let tx = crate::editor::Tx { to, window: Default::default() };
        let mut ed = Editor::new((120, 20), Default::default(), root.clone(), tx);
        let new_side = |ed: &mut Editor, what: What, staged: bool| {
            let files = name_status("M\0a\0", staged);
            ed.diff_tab(root.clone(), what, files, vec![], None, 0);
            let b = &ed.bufs[&ed.wins[&ed.diff().unwrap().wins[1]].buf];
            (b.text.text().trim().to_string(), !b.readonly)
        };
        let commits = |a: &str, b: &str| What::Commits(a.into(), b.into());
        assert_eq!(new_side(&mut ed, commits("HEAD~2", "HEAD"), false), ("three".into(), true));
        assert_eq!(new_side(&mut ed, commits("HEAD~2", "HEAD~1"), false), ("two".into(), false));
        assert_eq!(new_side(&mut ed, commits("HEAD^", "HEAD"), false), ("three".into(), true));
        write("four\n");
        git("add a");
        ed.check_disk();
        assert_eq!(new_side(&mut ed, What::Work(None), true), ("four".into(), true));
        assert_eq!(new_side(&mut ed, commits("HEAD^", "HEAD"), false), ("three".into(), false));
        assert_eq!(new_side(&mut ed, commits("HEAD~2", "HEAD"), false), ("four".into(), true));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn s_on_a_folder_stages_and_unstages_all_files_in_it() {
        let root = std::env::temp_dir().join(format!("nib-stage-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src/deep")).unwrap();
        let git = |args: &str| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false"];
            git::run(&root, &who.into_iter().chain(args.split(' ')).collect::<Vec<_>>()).unwrap();
        };
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        git("init -q");
        ["src/deep/gone", "src/edited", "src2", "top"].iter().for_each(|n| write(n, &format!("{n}\n")));
        git("add -A");
        git("commit -qm x");
        std::fs::remove_file(root.join("src/deep/gone")).unwrap();
        ["src/deep/new", "src/edited", "src2", "top"].iter().for_each(|n| write(n, "changed\n"));
        git("mv top src/moved");
        git("reset -q");
        let (to, rx) = std::sync::mpsc::channel();
        let tx = crate::editor::Tx { to, window: Default::default() };
        let mut ed = Editor::new((120, 20), Default::default(), root.clone(), tx);
        ed.diff_tab(root.clone(), What::Work(None), work_files(&root, &None), vec![], None, 0);
        ed.focus_files();
        let mut press = |staged: bool| {
            let d = ed.diff().unwrap();
            let hit = |e: &Entry| matches!(e, Entry::Dir(i, 1) if d.files[*i].staged == staged);
            let line = d.entries.iter().position(hit).unwrap();
            ed.set_cur(pos(line, 0));
            let before = d_files(&ed);
            ed.key(crate::key::parse_keys("s")[0]);
            while d_files(&ed) == before {
                if let crate::editor::Msg::Job(job) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                    job(&mut ed);
                }
            }
            let open = ed.diff().unwrap().file().unwrap().path.display().to_string();
            (git::text(&root, &["diff", "--cached", "--name-only", "--no-renames"]).unwrap(), open)
        };
        let all = "src/deep/gone\nsrc/deep/new\nsrc/edited\nsrc/moved\n";
        assert_eq!(press(false), (all.into(), "src2".into()));
        assert_eq!(press(true).0, "");
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn d_files(ed: &Editor) -> Vec<DiffFile> {
        ed.diff().unwrap().files.clone()
    }

    #[test]
    fn rows_pair_lines_and_fold_the_rest() {
        let old: Vec<String> = (0..40).map(|i| format!("line number {i}")).collect();
        let mut new = old.clone();
        new[20] = "line number twenty".into();
        new.insert(20, "zzz".into());
        let hunks = git::diff(&old, &new);
        let r = rows(&old, &new, &hunks, |_| false, &HashMap::from([(0, 2)]));
        assert_eq!(r[0], Row::Fold { old: 0..14, new: 0..14 });
        assert_eq!(r[7], Row::Note { hunk: 0, line: 0 });
        assert_eq!(r[9], Row::Line { old: None, new: Some(20), changed: true });
        assert_eq!(r[10], Row::Line { old: Some(20), new: Some(21), changed: true });
        assert_eq!(r[r.len() - 1], Row::Fold { old: 27..40, new: 28..41 });
        assert_eq!(rows(&old, &old, &[], |_| true, &HashMap::new()).len(), 40);
    }
}
