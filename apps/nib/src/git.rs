//! Reads and changes the git repository through the `git` command.

use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use imara_diff::{Algorithm, Diff, InternedInput};

/// Lines that differ. Both ranges count from 0.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

pub fn diff(old: &[String], new: &[String]) -> Vec<Hunk> {
    let mut input = InternedInput::default();
    input.update_before(old.iter().map(String::as_str));
    input.update_after(new.iter().map(String::as_str));
    let mut d = Diff::compute(Algorithm::Histogram, &input);
    d.postprocess_lines(&input);
    let r = |r: Range<u32>| r.start as usize..r.end as usize;
    d.hunks().map(|h| Hunk { old: r(h.before), new: r(h.after) }).collect()
}

/// A merge conflict in a file, by the lines of its markers.
#[derive(Debug, PartialEq)]
pub struct Conflict {
    pub start: usize,
    pub base: Option<usize>,
    pub middle: usize,
    pub end: usize,
}

impl Conflict {
    /// The lines of a side: `o` ours, `t` theirs, `b` the base.
    pub fn side(&self, c: char) -> Option<Range<usize>> {
        match c {
            'o' => Some(self.start + 1..self.base.unwrap_or(self.middle)),
            't' => Some(self.middle + 1..self.end),
            _ => self.base.map(|b| b + 1..self.middle),
        }
    }
}

pub fn conflicts(lines: &[String]) -> Vec<Conflict> {
    let mut out = Vec::new();
    let (mut start, mut base, mut middle) = (None, None, None);
    for (i, s) in lines.iter().enumerate() {
        if s.starts_with("<<<<<<< ") {
            (start, base, middle) = (Some(i), None, None);
        } else if s.starts_with("||||||| ") && start.is_some() && middle.is_none() {
            base = Some(i);
        } else if s == "=======" && start.is_some() && middle.is_none() {
            middle = Some(i);
        } else if s.starts_with(">>>>>>> ")
            && let (Some(start), Some(middle)) = (start.take(), middle)
        {
            out.push(Conflict { start, base, middle, end: i });
        }
    }
    out
}

/// The part that differs in two versions of a line, as byte ranges.
pub fn inner(a: &str, b: &str) -> (Range<usize>, Range<usize>) {
    let head: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let tail: usize = a[head..]
        .chars()
        .rev()
        .zip(b[head..].chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum();
    (head..a.len() - tail, head..b.len() - tail)
}

/// Runs git and gives its output, or its error text.
pub fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    run_with(dir, args, None)
}

pub fn run_with(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args).env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C");
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("git: {e}"))?;
    if let (Some(s), Some(mut to)) = (stdin, child.stdin.take()) {
        to.write_all(s).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("fatal: ").to_string())
    }
}

pub fn text(dir: &Path, args: &[&str]) -> Result<String, String> {
    run(dir, args).map(|b| String::from_utf8_lossy(&b).into_owned())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repo {
    pub root: PathBuf,
    pub dir: PathBuf,
    pub head: String,
}

pub fn repo(dir: &Path) -> Option<Repo> {
    let s = text(dir, &["rev-parse", "--show-toplevel", "--absolute-git-dir"]).ok()?;
    let mut l = s.lines();
    let (root, dir) = (PathBuf::from(l.next()?), PathBuf::from(l.next()?));
    let head = text(&root, &["symbolic-ref", "--short", "-q", "HEAD"])
        .or_else(|_| text(&root, &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_default();
    Some(Repo { root, dir, head: head.trim().into() })
}

fn parts(path: &Path) -> Option<(&Path, String)> {
    let dir = path.parent()?;
    Some((dir, format!("./{}", path.file_name()?.to_str()?)))
}

/// A file at a revision. An empty `rev` is the index.
pub fn show(path: &Path, rev: &str) -> Option<String> {
    let (dir, name) = parts(path)?;
    let b = run(dir, &["show", &format!("{rev}:{name}")]).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

pub fn to_lines(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    s.strip_suffix('\n').unwrap_or(s).split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
}

/// The part of a hunk in the lines `a..b` of the new text.
pub fn part(h: &Hunk, a: usize, b: usize) -> Option<Hunk> {
    if h.new.is_empty() {
        return (a..b).contains(&h.new.start.saturating_sub(1)).then(|| h.clone());
    }
    let new = h.new.start.max(a)..h.new.end.min(b);
    if new.is_empty() {
        return None;
    }
    if new == h.new {
        return Some(h.clone());
    }
    let n = h.old.len();
    let from = (new.start - h.new.start).min(n);
    let to = if new.end == h.new.end { n } else { (new.end - h.new.start).min(n) };
    Some(Hunk { old: h.old.start + from..h.old.start + to, new })
}

/// Puts hunks of the new text into the index.
pub fn stage(path: &Path, base: &[String], new: &[String], hunks: &[Hunk]) -> Result<(), String> {
    let (dir, name) = parts(path).ok_or("no file name")?;
    let entry = text(dir, &["ls-files", "-s", "--full-name", "--", &name])?;
    let Some((mode, rel)) = entry.lines().next().and_then(|l| Some((l.split(' ').next()?, l.split_once('\t')?.1)))
    else {
        return run(dir, &["add", "--", &name]).map(drop);
    };
    let old = show(path, "").unwrap_or_default();
    let mut lines: Vec<&str> = Vec::new();
    let mut at = 0;
    for h in hunks {
        lines.extend(base[at..h.old.start].iter().map(String::as_str));
        lines.extend(new[h.new.clone()].iter().map(String::as_str));
        at = h.old.end;
    }
    lines.extend(base[at..].iter().map(String::as_str));
    let end = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let mut s = lines.join(end);
    let touches_end = hunks.last().is_some_and(|h| h.old.end == base.len());
    if !s.is_empty() && (old.ends_with('\n') || old.is_empty() || touches_end) {
        s.push_str(end);
    }
    let hash = run_with(dir, &["hash-object", "-w", "--stdin", "--path", &name], Some(s.as_bytes()))?;
    let hash = String::from_utf8_lossy(&hash).trim().to_string();
    run(dir, &["update-index", "--cacheinfo", &format!("{mode},{hash},{rel}")]).map(drop)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Blame {
    pub hash: String,
    pub author: String,
    pub time: i64,
    pub summary: String,
}

impl Blame {
    pub fn committed(&self) -> bool {
        !self.hash.starts_with("00000000")
    }
}

/// Who last changed the lines `range` (from 0), with the text of the buffer as the newest version.
pub fn blame(path: &Path, text_now: &str, range: Option<Range<usize>>) -> Result<Vec<Blame>, String> {
    let (dir, name) = parts(path).ok_or("no file name")?;
    let lines = range.map(|r| format!("{},{}", r.start + 1, r.end));
    let mut args = vec!["blame", "--porcelain", "--contents", "-"];
    if let Some(l) = &lines {
        args.extend(["-L", l]);
    }
    args.extend(["--", &name]);
    let out = run_with(dir, &args, Some(text_now.as_bytes()))?;
    let me = text(dir, &["config", "user.name"]).unwrap_or_default();
    let mut commits: HashMap<String, Blame> = HashMap::new();
    let mut all = Vec::new();
    let mut hash = String::new();
    for l in String::from_utf8_lossy(&out).lines() {
        if l.starts_with('\t') {
            all.push(hash.clone());
            continue;
        }
        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
        if k.len() >= 40 && k.bytes().all(|b| b.is_ascii_hexdigit()) {
            hash = k.into();
            commits.entry(hash.clone()).or_insert(Blame {
                hash: hash.clone(),
                author: String::new(),
                time: 0,
                summary: String::new(),
            });
            continue;
        }
        let Some(b) = commits.get_mut(&hash) else { continue };
        match k {
            "author" => b.author = if v == me.trim() { "You".into() } else { v.into() },
            "author-time" => b.time = v.parse().unwrap_or(0),
            "summary" => b.summary = v.into(),
            _ => {}
        }
    }
    Ok(all.iter().map(|h| commits[h].clone()).collect())
}

/// How long ago, like `3 days ago`.
pub fn ago(time: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let s = (now - time).max(0);
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86400 => (s / 3600, "hour"),
        86400..2592000 => (s / 86400, "day"),
        2592000..31536000 => (s / 2592000, "month"),
        _ => (s / 31536000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The two status letters of each changed path, from the root of the repository.
pub fn status(root: &Path) -> Vec<(String, PathBuf, Option<PathBuf>)> {
    let Ok(out) = run(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]) else { return vec![] };
    let s = String::from_utf8_lossy(&out).into_owned();
    let mut parts = s.split('\0');
    let mut v = Vec::new();
    while let Some(p) = parts.next() {
        let (Some(xy), Some(name)) = (p.get(..2), p.get(3..)) else { continue };
        let from = xy.contains(['R', 'C']).then(|| parts.next().map(PathBuf::from)).flatten();
        v.push((xy.to_string(), PathBuf::from(name), from));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn stages_only_the_picked_lines() {
        let d = std::env::temp_dir().join(format!("nib-git-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        run(&d, &["init", "-q"]).unwrap();
        let f = d.join("a.txt");
        std::fs::write(&f, "a\nb\nc\nd").unwrap();
        run(&d, &["add", "a.txt"]).unwrap();
        let (base, new) = (l("a b c d"), l("a x y c d e"));
        let hunks = diff(&base, &new);
        assert_eq!(hunks.len(), 2);
        stage(&f, &base, &new, &[part(&hunks[0], 1, 2).unwrap()]).unwrap();
        assert_eq!(show(&f, "").unwrap(), "a\nx\nc\nd");
        stage(&f, &base, &new, &hunks).unwrap();
        assert_eq!(show(&f, "").unwrap(), "a\nx\ny\nc\nd\ne\n");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
