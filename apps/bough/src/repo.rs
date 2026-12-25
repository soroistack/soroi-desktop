//! Reads a repository: refs, status, history, and the files and patches of a commit.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::UNIX_EPOCH;

use crate::diff::Diff;
use crate::git::{Git, READ_CAP};

/// Commits per page of history.
pub const PAGE: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// `main`, or `origin/main` for a remote branch.
    pub name: String,
    pub sha: String,
    /// Like `origin/main`. Empty when it follows nothing.
    pub upstream: String,
    /// The remote of the upstream, like `origin`.
    pub remote: String,
    pub ahead: usize,
    pub behind: usize,
    /// The upstream was deleted on the remote.
    pub gone: bool,
    /// Another worktree that has this branch checked out.
    pub worktree: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    pub sha: String,
    pub message: String,
    /// The commit it was made on.
    pub base: String,
    /// The commit git keeps the index in. The graph leaves it out.
    index: String,
    /// The commit that holds the untracked files.
    pub untracked: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflict,
}

impl Kind {
    fn from_letter(c: char) -> Option<Kind> {
        match c {
            'A' | 'C' => Some(Kind::Added),
            'M' | 'T' => Some(Kind::Modified),
            'D' => Some(Kind::Deleted),
            'R' => Some(Kind::Renamed),
            'U' => Some(Kind::Conflict),
            _ => None,
        }
    }
}

/// One file with uncommitted changes. It can be in both lists, with a part staged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    /// The old path of a rename.
    pub orig: Option<String>,
    pub staged: Option<Kind>,
    pub unstaged: Option<Kind>,
    /// Changes when the file or its staged part changes, so an open diff knows it is old.
    pub stamp: u64,
}

/// A merge, rebase or cherry-pick that stopped, mostly on conflicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    Merge,
    CherryPick,
    Revert,
    /// The branch, and the step it stopped at.
    Rebase {
        branch: String,
        step: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// None before the first commit.
    pub head: Option<String>,
    /// None when no branch is checked out.
    pub branch: Option<String>,
    pub locals: Vec<Branch>,
    pub remotes: Vec<Branch>,
    pub remote_names: Vec<String>,
    pub tags: Vec<Tag>,
    pub stashes: Vec<Stash>,
    pub changes: Vec<Change>,
    pub pending: Option<Pending>,
}

impl State {
    pub fn current(&self) -> Option<&Branch> {
        let name = self.branch.as_ref()?;
        self.locals.iter().find(|b| b.name == *name)
    }

    /// True when both draw the same commits.
    pub fn same_history(&self, o: &State) -> bool {
        let tips = |s: &State| -> Vec<String> {
            let refs = s.locals.iter().chain(&s.remotes).map(|b| &b.sha).chain(s.tags.iter().map(|t| &t.sha));
            refs.chain(s.stashes.iter().map(|x| &x.sha)).cloned().collect()
        };
        self.head == o.head && tips(self) == tips(o)
    }
}

pub fn state(git: &Git) -> Result<State, String> {
    let mut s = State::default();
    let status = git.read(&["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"])?;
    read_status(git, &String::from_utf8_lossy(&status), &mut s);

    let format = "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(symref)%00%(upstream:short)%00%(upstream:remotename)%00%(upstream:track,nobracket)%00%(worktreepath)";
    let refs = git.read_text(&["for-each-ref", format, "refs/heads", "refs/remotes", "refs/tags"])?;
    for line in refs.lines() {
        let f: Vec<&str> = line.split('\0').collect();
        let [name, sha, peeled, symref, upstream, remote, track, worktree] = f[..] else { continue };
        if let Some(name) = name.strip_prefix("refs/tags/") {
            // An annotated tag points at a tag object. The commit is behind it.
            let sha = if peeled.is_empty() { sha } else { peeled };
            s.tags.push(Tag { name: name.into(), sha: sha.into() });
            continue;
        }
        // origin/HEAD only names the remote's default branch.
        if !symref.is_empty() {
            continue;
        }
        let count = |word: &str| {
            let n = track.split(", ").find_map(|p| p.strip_prefix(word)).and_then(|n| n.trim().parse().ok());
            n.unwrap_or(0)
        };
        let local = name.strip_prefix("refs/heads/");
        let short = local.or_else(|| name.strip_prefix("refs/remotes/")).unwrap_or(name);
        let b = Branch {
            name: short.into(),
            sha: sha.into(),
            upstream: upstream.into(),
            remote: remote.into(),
            ahead: count("ahead "),
            behind: count("behind "),
            gone: track == "gone",
            worktree: Some(PathBuf::from(worktree)).filter(|w| !worktree.is_empty() && *w != git.root),
        };
        if local.is_some() { s.locals.push(b) } else { s.remotes.push(b) }
    }
    s.remote_names = git.read_text(&["remote"])?.lines().map(str::to_string).collect();

    if git.read(&["rev-parse", "-q", "--verify", "refs/stash"]).is_ok() {
        let list = git.read_text(&["stash", "list", "--format=%H%x00%P%x00%gs"])?;
        for line in list.lines() {
            let mut f = line.splitn(3, '\0');
            let (sha, parents, message) = (f.next(), f.next(), f.next());
            let mut parents = parents.unwrap_or("").split(' ');
            let (Some(sha), Some(base), Some(index)) = (sha, parents.next(), parents.next()) else { continue };
            s.stashes.push(Stash {
                sha: sha.into(),
                message: message.unwrap_or("").into(),
                base: base.into(),
                index: index.into(),
                untracked: parents.next().map(Into::into),
            });
        }
    }
    s.pending = pending(git)?;
    Ok(s)
}

fn read_status(git: &Git, text: &str, s: &mut State) {
    let mut parts = text.split('\0');
    while let Some(p) = parts.next() {
        if let Some(v) = p.strip_prefix("# branch.oid ") {
            s.head = (v != "(initial)").then(|| v.into());
        } else if let Some(v) = p.strip_prefix("# branch.head ") {
            s.branch = (v != "(detached)").then(|| v.into());
        }
        // Fields before the path: 1 changed, 2 renamed, u in conflict, ? untracked.
        let fields = match p.as_bytes().first() {
            Some(b'1') => 8,
            Some(b'2') => 9,
            Some(b'u') => 10,
            Some(b'?') => 1,
            _ => continue,
        };
        let f: Vec<&str> = p.splitn(fields + 1, ' ').collect();
        let Some(path) = f.get(fields) else { continue };
        let mut xy = f[1].chars();
        let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
        let (staged, unstaged) = match fields {
            1 => (None, Some(Kind::Untracked)),
            10 => (None, Some(Kind::Conflict)),
            _ => (Kind::from_letter(x), Kind::from_letter(y)),
        };
        let orig = if fields == 9 { parts.next().map(str::to_string) } else { None };
        let mut h = std::hash::DefaultHasher::new();
        if fields > 1 {
            f[..fields].hash(&mut h);
        }
        if unstaged.is_some()
            && let Ok(m) = std::fs::symlink_metadata(git.root.join(path))
        {
            let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            (m.len(), at.map(|d| d.as_nanos())).hash(&mut h);
        }
        s.changes.push(Change { path: path.to_string(), orig, staged, unstaged, stamp: h.finish() });
    }
}

fn pending(git: &Git) -> Result<Option<Pending>, String> {
    let dir = PathBuf::from(git.read_text(&["rev-parse", "--absolute-git-dir"])?);
    let text = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap_or_default().trim().to_string();
    for (d, step, last) in [("rebase-merge", "msgnum", "end"), ("rebase-apply", "next", "last")] {
        if dir.join(d).is_dir() {
            let branch = text(&format!("{d}/head-name"));
            let branch = branch.strip_prefix("refs/heads/").unwrap_or("").to_string();
            let step = format!("{} of {}", text(&format!("{d}/{step}")), text(&format!("{d}/{last}")));
            return Ok(Some(Pending::Rebase { branch, step }));
        }
    }
    let has = |f: &str| dir.join(f).exists();
    Ok(if has("MERGE_HEAD") {
        Some(Pending::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(Pending::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(Pending::Revert)
    } else {
        None
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub subject: String,
}

/// The arguments that name every commit in the graph.
fn tips(s: &State) -> Vec<String> {
    let mut v: Vec<String> = ["--branches", "--remotes", "--tags"].map(String::from).into();
    v.extend(s.head.clone());
    v.extend(s.stashes.iter().map(|x| x.sha.clone()));
    v
}

pub struct Page {
    pub commits: Vec<Commit>,
    pub done: bool,
}

/// Streams the history newest first. Each `()` on the returned sender asks for one more page, and dropping
/// it stops git. The first page has `first` commits, so a reload keeps the place in a long list.
pub fn history(git: &Git, s: &State, first: usize, send: impl Fn(Result<Page, String>) + Send + 'static) -> Sender<()> {
    let (more, wanted) = channel();
    let mut args: Vec<String> =
        ["log", "--date-order", "-z", "--no-color", "--no-decorate", "--no-patch"].map(String::from).into();
    args.push("--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s".into());
    args.extend(tips(s));
    args.push("--".into());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut cmd = git.reader(&args);
    let stashes: HashSet<String> = s.stashes.iter().map(|x| x.sha.clone()).collect();
    let hidden: HashSet<String> =
        s.stashes.iter().flat_map(|x| x.untracked.iter().chain([&x.index]).cloned().collect::<Vec<_>>()).collect();
    let empty = s.head.is_none() && s.locals.is_empty() && s.remotes.is_empty() && s.tags.is_empty();
    std::thread::spawn(move || {
        if empty {
            return send(Ok(Page { commits: Vec::new(), done: true }));
        }
        let child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => return send(Err(format!("cannot run git: {e}"))),
        };
        if let Some(out) = child.stdout.take() {
            pages(BufReader::new(out), first, &stashes, &hidden, &wanted, &send);
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    more
}

fn pages(
    mut out: impl BufRead,
    first: usize,
    stashes: &HashSet<String>,
    hidden: &HashSet<String>,
    wanted: &Receiver<()>,
    send: &impl Fn(Result<Page, String>),
) {
    let mut size = first.max(PAGE);
    let mut buf = Vec::new();
    loop {
        let mut commits = Vec::with_capacity(size);
        let mut done = false;
        while commits.len() < size {
            buf.clear();
            match out.read_until(0, &mut buf) {
                Ok(0) | Err(_) => {
                    done = true;
                    break;
                }
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&buf);
            let mut f = text.trim_end_matches('\0').splitn(6, '\x1f');
            let mut next = || f.next().unwrap_or("").to_string();
            let (sha, parents, author, email, time, subject) = (next(), next(), next(), next(), next(), next());
            if hidden.contains(&sha) {
                continue;
            }
            let mut parents: Vec<String> = parents.split_whitespace().map(str::to_string).collect();
            if stashes.contains(&sha) {
                parents.truncate(1);
            }
            commits.push(Commit { sha, parents, author, email, time: time.parse().unwrap_or(0), subject });
        }
        send(Ok(Page { commits, done }));
        if done || wanted.recv().is_err() {
            return;
        }
        size = PAGE;
    }
}

/// The commits whose whole message has `text`.
pub fn grep(git: &Git, s: &State, text: &str) -> Result<HashSet<String>, String> {
    let grep = format!("--grep={text}");
    let mut args: Vec<String> = ["log", "-i", "-F", &grep, "--format=%H", "--no-patch"].map(String::from).into();
    args.extend(tips(s));
    args.push("--".into());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(git.read_text(&args)?.lines().map(str::to_string).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub orig: Option<String>,
    pub kind: Kind,
    /// Added and removed lines. None for a binary file.
    pub lines: Option<(u32, u32)>,
    /// The commit and parent the patch is between. A stash keeps untracked files in another commit.
    pub sha: String,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    /// The message below its first line.
    pub body: String,
    pub committer: String,
    pub files: Vec<FileChange>,
}

pub fn details(git: &Git, sha: &str, parent: Option<&str>, untracked: Option<&str>) -> Result<Details, String> {
    let text = git.read_text(&["show", "-s", "--no-color", "--format=%cn%x00%b", sha, "--"])?;
    let (committer, body) = text.split_once('\0').unwrap_or(("", ""));
    let mut files = commit_files(git, sha, parent)?;
    if let Some(u) = untracked {
        files.extend(commit_files(git, u, None)?);
    }
    Ok(Details { body: body.trim().into(), committer: committer.into(), files })
}

/// The two sides of a commit's patch. A merge is compared with its first parent.
fn sides<'a>(sha: &'a str, parent: Option<&'a str>) -> [&'a str; 2] {
    [parent.unwrap_or("--root"), sha]
}

fn commit_files(git: &Git, sha: &str, parent: Option<&str>) -> Result<Vec<FileChange>, String> {
    let [a, b] = sides(sha, parent);
    let out = git.read(&["diff-tree", "-r", "-z", "-M", "--no-commit-id", "--raw", "--numstat", a, b, "--"])?;
    let text = String::from_utf8_lossy(&out);
    let mut parts = text.split('\0').peekable();
    let mut files = Vec::new();
    // First the raw records: ":100644 100644 a b R90", then one path, or two for a rename.
    while let Some(p) = parts.next_if(|p| p.starts_with(':')) {
        let letter = p.rsplit(' ').next().and_then(|s| s.chars().next()).unwrap_or('M');
        let kind = Kind::from_letter(letter).unwrap_or(Kind::Modified);
        let mut path = parts.next().unwrap_or("").to_string();
        let mut orig = None;
        if matches!(letter, 'R' | 'C') {
            orig = Some(std::mem::replace(&mut path, parts.next().unwrap_or("").to_string()));
        }
        let (sha, parent) = (sha.to_string(), parent.map(str::to_string));
        files.push(FileChange { path, orig, kind, lines: None, sha, parent });
    }
    // Then the line counts: "3\t1\tpath", or "3\t1\t" and two paths.
    let mut counts = HashMap::new();
    while let Some(p) = parts.next() {
        let mut f = p.splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (f.next(), f.next(), f.next()) else { continue };
        let path = if path.is_empty() { parts.nth(1).unwrap_or("") } else { path };
        if let (Ok(a), Ok(d)) = (add.parse(), del.parse()) {
            counts.insert(path.to_string(), (a, d));
        }
    }
    for f in &mut files {
        f.lines = counts.get(&f.path).copied();
    }
    Ok(files)
}

const PATCH: [&str; 8] = [
    "-p",
    "-U3",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--inter-hunk-context=0",
];

pub fn commit_diff(git: &Git, f: &FileChange) -> Result<Diff, String> {
    let [a, b] = sides(&f.sha, f.parent.as_deref());
    let mut args = vec!["diff-tree", "-r", "-M", "--no-commit-id"];
    args.extend(PATCH);
    args.extend([a, b, "--", &f.path]);
    args.extend(f.orig.as_deref());
    git.read_ok(&args, &[0], READ_CAP).map(|o| Diff::parse(&o.bytes, o.cut))
}

pub fn work_diff(git: &Git, c: &Change, staged: bool) -> Result<Diff, String> {
    let mut args = vec!["diff", "--no-relative"];
    args.extend(PATCH);
    let mut codes = [0].as_slice();
    if c.unstaged == Some(Kind::Untracked) {
        args.extend(["--no-index", "--", "/dev/null", &c.path]);
        // 1 only says that the files differ.
        codes = &[0, 1];
    } else if staged {
        args.extend(["--cached", "-M", "--", &c.path]);
        args.extend(c.orig.as_deref());
    } else {
        args.extend(["--", &c.path]);
    }
    git.read_ok(&args, codes, READ_CAP).map(|o| Diff::parse(&o.bytes, o.cut))
}
