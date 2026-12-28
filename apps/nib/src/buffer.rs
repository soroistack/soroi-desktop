//! An open file: text, history, highlights, diagnostics and git state.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::color::Style;
use crate::git::Hunk;
use crate::syntax::{self, Kind, Syntax};
use crate::text::{Edit, Pos, Text, Undo, pos};

pub type BufId = usize;

/// What the buffer holds. The panels are read-only buffers with their own keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    File,
    /// Read-only text: help, output, the old side of a diff.
    Scratch,
    Tree,
    DiffFiles,
    Graph,
    List,
    Terminal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub start: Pos,
    pub end: Pos,
    /// 1 error, 2 warning, 3 info, 4 hint.
    pub severity: u8,
    pub message: String,
    pub source: String,
    pub code: String,
    /// The server's own copy, for code actions.
    pub raw: serde_json::Value,
}

/// A coloured part of a line in a panel.
pub type Span = (std::ops::Range<usize>, Style);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stamp {
    time: SystemTime,
    len: u64,
}

pub fn stamp(p: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(p).ok()?;
    Some(Stamp { time: m.modified().ok()?, len: m.len() })
}

pub struct Buffer {
    pub id: BufId,
    pub role: Role,
    pub path: Option<PathBuf>,
    /// The title of a buffer without a file.
    pub title: String,
    pub text: Text,
    /// Goes up with every change.
    pub version: u64,
    pub undo: Undo,
    /// The undo position that is on disk. `None` when no undo leads there.
    saved: Option<usize>,
    pub marks: HashMap<char, Pos>,
    /// The places of earlier changes, for `g;`.
    pub changes: Vec<Pos>,
    /// The change that `g;` went to. After the last one when there is a new change.
    pub change_at: usize,
    pub last_visual: Option<(Pos, Pos, char)>,
    pub kind: &'static Kind,
    pub syntax: Option<Syntax>,
    /// Edits the syntax tree has seen but not parsed.
    pub stale: bool,
    pub width: usize,
    pub tabs: bool,
    pub crlf: bool,
    pub latin1: bool,
    pub readonly: bool,
    pub disk: Option<Stamp>,
    /// Set when the file changed on disk while the buffer has other changes.
    pub conflict: bool,
    /// The file had merge conflicts when it was read.
    pub unmerged: bool,
    pub diags: HashMap<usize, Vec<Diag>>,
    /// The text in the git index.
    pub base: Option<Arc<Vec<String>>>,
    pub hunks: Vec<Hunk>,
    pub hunks_version: u64,
    /// Who changed each line, for the text of a version.
    pub blame: Option<(u64, Vec<crate::git::Blame>)>,
    pub spans: Vec<Vec<Span>>,
    /// Edits the language servers have not seen, with the UTF-16 column of their start.
    pub unsent: Vec<(Edit, usize)>,
    /// From the session, and no window showed it yet.
    pub asleep: bool,
    /// When it was last shown, for the buffer list.
    pub used: u64,
}

impl Buffer {
    pub fn new(id: BufId, role: Role, title: &str, content: &str) -> Buffer {
        Buffer {
            id,
            role,
            path: None,
            title: title.into(),
            text: Text::new(content),
            version: 1,
            undo: Undo::default(),
            saved: Some(0),
            marks: HashMap::new(),
            changes: Vec::new(),
            change_at: 0,
            last_visual: None,
            kind: syntax::PLAIN,
            syntax: None,
            stale: false,
            width: 2,
            tabs: false,
            crlf: false,
            latin1: false,
            readonly: role != Role::File,
            disk: None,
            conflict: false,
            unmerged: false,
            diags: HashMap::new(),
            base: None,
            hunks: Vec::new(),
            hunks_version: 0,
            blame: None,
            spans: Vec::new(),
            unsent: Vec::new(),
            asleep: false,
            used: 0,
        }
    }

    pub fn open(id: BufId, path: &Path) -> std::io::Result<Buffer> {
        let mut b = Buffer::new(id, Role::File, "", "");
        b.path = Some(path.to_path_buf());
        b.disk = stamp(path);
        match std::fs::read(path) {
            Ok(bytes) => b.fill(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        b.kind = syntax::detect(Some(path), b.text.line(0));
        b.guess_indent();
        if let Some(m) = std::fs::metadata(path).ok()
            && m.permissions().readonly()
        {
            b.readonly = true;
        }
        b.load_undo();
        Ok(b)
    }

    fn fill(&mut self, bytes: Vec<u8>) {
        if bytes.iter().take(8000).any(|b| *b == 0) {
            self.readonly = true;
            self.title = "binary".into();
        }
        let s = String::from_utf8(bytes).unwrap_or_else(|e| {
            self.latin1 = true;
            e.into_bytes().iter().map(|b| *b as char).collect()
        });
        self.unmerged = s.lines().any(|l| l.starts_with("<<<<<<< "));
        self.crlf = s.split_inclusive('\n').take(20).any(|l| l.ends_with("\r\n"));
        self.text = if self.crlf { Text::new(&s.replace("\r\n", "\n")) } else { Text::new(&s) };
    }

    /// Finds the indent the file uses. Without a sign it stays at two spaces.
    fn guess_indent(&mut self) {
        let mut tabs = 0;
        let mut steps = [0usize; 9];
        let mut last = 0;
        for l in self.text.lines.iter().take(1000) {
            if l.trim().is_empty() {
                continue;
            }
            if l.starts_with('\t') {
                tabs += 1;
                continue;
            }
            let n = l.len() - l.trim_start_matches(' ').len();
            // ` * ` lines of block comments are off by one.
            if l[n..].starts_with('*') {
                continue;
            }
            let d = n.abs_diff(last);
            if n > last && (2..=8).contains(&d) {
                steps[d] += 1;
            }
            last = n;
        }
        let best = (2..=8).max_by_key(|d| (steps[*d], 9 - d)).filter(|d| steps[*d] > 0);
        self.tabs = tabs > steps.iter().sum::<usize>();
        self.width = match best {
            _ if self.tabs => 4,
            Some(d) => d,
            None if matches!(self.kind.name, "php" | "python" | "rust" | "blade") => 4,
            None => 2,
        };
        if self.kind.name == "go" || self.kind.name == "make" {
            self.tabs = true;
            self.width = 4;
        }
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None if self.title.is_empty() => "Untitled".into(),
            None => self.title.clone(),
        }
    }

    pub fn conflicts(&self) -> Vec<crate::git::Conflict> {
        if self.unmerged { crate::git::conflicts(&self.text.lines) } else { Vec::new() }
    }

    /// The empty text that is there before a file is open.
    pub fn is_blank(&self) -> bool {
        self.is_file()
            && self.path.is_none()
            && !self.modified()
            && self.text.len() == 1
            && self.text.line(0).is_empty()
    }

    pub fn is_file(&self) -> bool {
        self.role == Role::File
    }

    pub fn modified(&self) -> bool {
        self.role == Role::File && (self.saved != Some(self.undo.at) || self.undo.pending())
    }

    pub fn mark_saved(&mut self) {
        self.commit();
        self.saved = Some(self.undo.at);
    }

    /// Changes the text. All changes go through here.
    pub fn replace(&mut self, a: Pos, b: Pos, new: &str) -> Edit {
        let e = self.text.replace(a, b, new);
        self.changed(&e);
        if self.saved.is_some_and(|s| s > self.undo.at) {
            self.saved = None;
        }
        self.undo.push(e.clone());
        e
    }

    fn changed(&mut self, e: &Edit) {
        self.version += 1;
        for m in self.marks.values_mut() {
            *m = m.shift(e.start, e.old_end, e.new_end);
        }
        for d in self.diags.values_mut().flatten() {
            d.start = d.start.shift(e.start, e.old_end, e.new_end);
            d.end = d.end.shift(e.start, e.old_end, e.new_end);
        }
        if let Some((a, b, _)) = &mut self.last_visual {
            *a = a.shift(e.start, e.old_end, e.new_end);
            *b = b.shift(e.start, e.old_end, e.new_end);
        }
        if let Some(s) = &mut self.syntax {
            s.edit(e, &self.text);
            self.stale = true;
        }
        if self.role == Role::File {
            let line = self.text.line(e.start.line);
            self.unsent.push((e.clone(), crate::text::to_utf16(line, e.start.col)));
        }
        self.marks.insert('.', e.start);
    }

    pub fn commit(&mut self) -> bool {
        let done = self.undo.commit();
        if done && let Some(p) = self.marks.get(&'.').copied() {
            if self.changes.last().is_none_or(|l| l.line != p.line) {
                self.changes.push(p);
            }
            if self.changes.len() > 100 {
                self.changes.remove(0);
            }
            self.change_at = self.changes.len();
        }
        done
    }

    /// Takes back one group, or applies it again. Gives the edits it made and the first changed line.
    /// The column is set when the cursor stood on that line before the change.
    pub fn step(&mut self, redo: bool) -> Option<(Vec<Edit>, usize, Option<usize>)> {
        self.undo.commit();
        let group = if redo {
            let g = self.undo.groups.get(self.undo.at)?.clone();
            self.undo.at += 1;
            g
        } else {
            self.undo.at = self.undo.at.checked_sub(1)?;
            self.undo.groups[self.undo.at].clone()
        };
        let edits: Vec<Edit> =
            if redo { group.edits.clone() } else { group.edits.iter().rev().map(Edit::inverse).collect() };
        // Finds the line for the cursor the way Vim does.
        let was = group.cursor.line;
        let mut top = usize::MAX;
        for (i, e) in edits.iter().enumerate() {
            let mut old = self.text.lines[e.start.line..=e.old_end.line].to_vec();
            let done = self.text.replace(e.start, e.old_end, &e.new);
            let mut new = &self.text.lines[e.start.line..=e.new_end.line];
            let mut line = e.start.line;
            // Whole lines put in or taken out: the line next to them is not part of the change.
            let text = if e.new.is_empty() { &e.old } else { &e.new };
            if text.starts_with('\n') && old[0].len() == e.start.col {
                (old, new, line) = (old.split_off(1), &new[1..], line + 1);
            } else if text.ends_with('\n') && e.start.col == 0 {
                old.pop();
                new = &new[..new.len() - 1];
            }
            if line < top {
                let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
                if (line..=line + new.len() + 1).contains(&(was + 1)) {
                    top = was;
                } else if same < new.len() {
                    top = line + same;
                } else if top == usize::MAX && i + 1 == edits.len() {
                    top = line;
                }
            }
            self.changed(&done);
        }
        if was + 1 == top {
            top = was;
        }
        let col = (was == top).then_some(group.cursor.col).or((top > self.text.last()).then_some(0));
        Some((edits, top.min(self.text.last()), col))
    }

    pub fn diagnostics(&self) -> impl Iterator<Item = &Diag> {
        self.diags.values().flatten()
    }

    fn bytes(&self) -> Vec<u8> {
        if self.text.len() == 1 && self.text.line(0).is_empty() {
            return Vec::new();
        }
        let mut s = self.text.text();
        if self.crlf {
            s = s.replace('\n', "\r\n");
        }
        // A character that Latin-1 lacks turns the file into UTF-8.
        if self.latin1 && s.chars().all(|c| (c as u32) < 256) {
            return s.chars().map(|c| c as u8).collect();
        }
        s.into_bytes()
    }

    /// The file changed on disk since it was read or written.
    pub fn disk_changed(&self) -> bool {
        self.path.as_deref().is_some_and(|p| {
            let now = stamp(p);
            now.is_some() && now != self.disk
        })
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        let path = self.path.clone().ok_or_else(|| std::io::Error::other("no file name"))?;
        write_file(&path, &self.bytes())?;
        self.disk = stamp(&path);
        self.conflict = false;
        self.mark_saved();
        self.save_undo();
        Ok(())
    }

    /// Reads the file again. The change is one undo step.
    pub fn reload(&mut self) -> std::io::Result<Vec<Edit>> {
        let Some(path) = self.path.clone() else { return Ok(vec![]) };
        let mut fresh = Buffer::new(0, Role::File, "", "");
        fresh.fill(std::fs::read(&path)?);
        self.disk = stamp(&path);
        self.crlf = fresh.crlf;
        self.latin1 = fresh.latin1;
        self.unmerged = fresh.unmerged;
        self.conflict = false;
        self.undo.commit();
        let edits = self.become_text(&fresh.text.lines);
        self.commit();
        self.saved = Some(self.undo.at);
        Ok(edits)
    }

    /// Turns the text into `lines` with small edits, so the cursor and the marks stay in place.
    pub fn become_text(&mut self, lines: &[String]) -> Vec<Edit> {
        let hunks = crate::git::diff(&self.text.lines, lines);
        let mut out = Vec::new();
        for h in hunks.iter().rev() {
            let new = &lines[h.new.clone()];
            out.push(self.replace_lines(h.old.start, h.old.end, new));
        }
        out
    }

    /// Replaces the lines `a..b`.
    pub fn replace_lines(&mut self, a: usize, b: usize, new: &[String]) -> Edit {
        let n = self.text.len();
        if new.is_empty() {
            return if b < n {
                self.replace(pos(a, 0), pos(b, 0), "")
            } else if a > 0 {
                let end = self.text.end();
                self.replace(pos(a - 1, self.text.line(a - 1).len()), end, "")
            } else {
                let end = self.text.end();
                self.replace(pos(0, 0), end, "")
            };
        }
        let mut s = new.join("\n");
        if a == b {
            if a < n {
                s.push('\n');
                return self.replace(pos(a, 0), pos(a, 0), &s);
            }
            s.insert(0, '\n');
            let end = self.text.end();
            return self.replace(end, end, &s);
        }
        self.replace(pos(a, 0), pos(b - 1, self.text.line(b - 1).len()), &s)
    }

    fn undo_file(&self) -> Option<PathBuf> {
        let name = self.path.as_deref()?.to_string_lossy().replace('/', "%");
        // File names have a limit of 255 bytes.
        let cut = name.char_indices().rev().map(|(i, _)| i).find(|i| name.len() - i >= 240).unwrap_or(0);
        Some(crate::settings::state_dir().join("undo").join(&name[cut..]))
    }

    fn save_undo(&self) {
        let Some(f) = self.undo_file() else { return };
        let skip = self.undo.groups.len().saturating_sub(500);
        if self.undo.at < skip {
            return;
        }
        let p = |p: Pos| serde_json::json!([p.line, p.col]);
        let groups: Vec<_> = self.undo.groups[skip..]
            .iter()
            .map(|g| {
                let edits: Vec<_> = g
                    .edits
                    .iter()
                    .map(|e| serde_json::json!([p(e.start), p(e.old_end), p(e.new_end), e.old, e.new]))
                    .collect();
                serde_json::json!([p(g.cursor), edits])
            })
            .collect();
        let v = serde_json::json!({ "hash": hash(&self.text), "at": self.undo.at - skip, "groups": groups });
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = private(&f, v.to_string().as_bytes());
    }

    /// Reads the history when it belongs to exactly this text.
    fn load_undo(&mut self) {
        let Some(s) = self.undo_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return };
        if v["hash"].as_u64() != Some(hash(&self.text)) {
            return;
        }
        let p = |v: &serde_json::Value| Some(pos(v[0].as_u64()? as usize, v[1].as_u64()? as usize));
        let groups: Option<Vec<_>> = v["groups"].as_array().map(|a| {
            a.iter()
                .filter_map(|g| {
                    let edits = g[1].as_array()?.iter().map(|e| {
                        Some(Edit {
                            start: p(&e[0])?,
                            old_end: p(&e[1])?,
                            new_end: p(&e[2])?,
                            old: e[3].as_str()?.into(),
                            new: e[4].as_str()?.into(),
                        })
                    });
                    Some(crate::text::Group { cursor: p(&g[0])?, edits: edits.collect::<Option<_>>()? })
                })
                .collect()
        });
        let (Some(groups), Some(at)) = (groups, v["at"].as_u64()) else { return };
        if at as usize <= groups.len() {
            self.undo.groups = groups;
            self.undo.at = at as usize;
            self.saved = Some(self.undo.at);
        }
    }
}

fn hash(t: &Text) -> u64 {
    // FNV-1a. It must stay the same between versions, which the hasher in std does not promise.
    let mut h = 0xcbf29ce484222325u64;
    for l in &t.lines {
        for b in l.bytes().chain(*b"\n") {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Writes a file only this user can read.
pub fn private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)
}

/// Writes through a second file and a rename, so a full disk or a crash never leaves half a file.
/// Files with hard links or another owner are written in place, because a rename would break those.
pub fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
        && !dir.exists()
    {
        std::fs::create_dir_all(dir)?;
    }
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let meta = std::fs::metadata(&real).ok();
    let tmp = real.with_file_name(format!(
        ".{}.nib-{}",
        real.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let mine = unsafe { libc::geteuid() };
    let safe = meta.as_ref().is_none_or(|m| m.is_file() && m.nlink() == 1 && m.uid() == mine);
    if safe && let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
        let done = f.write_all(bytes).and_then(|_| f.sync_data()).and_then(|_| {
            if let Some(m) = &meta {
                f.set_permissions(m.permissions())?;
                let gid = m.gid();
                if f.metadata()?.gid() != gid {
                    std::os::unix::fs::fchown(&f, None, Some(gid))?;
                }
            }
            std::fs::rename(&tmp, &real)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        return done;
    }
    std::fs::write(&real, bytes)
}
