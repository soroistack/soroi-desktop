//! Cleanup without Claude. Dispatch removes what a done task left behind by itself: the
//! processes its turns left running, its merged worktrees and branches, its Rust build files and its
//! /tmp files.
//! What it cannot remove safely stays where it is. Only unpushed work of this task alone makes the
//! card ask you.

use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

/// A process a turn left running, by pid and start time, so a reused pid never matches.
#[derive(Clone, Debug, PartialEq)]
struct Proc {
    pid: i32,
    start: u64,
    cmd: String,
}

/// What one cleanup gets to work with.
#[derive(Clone)]
pub struct Job {
    pub id: u64,
    pub cwd: PathBuf,
    /// When the card was made. Only /tmp entries born after it are the task's own.
    pub created: i64,
    pub transcript: Option<PathBuf>,
    /// The Claude Code process of the last turn. Cleanup waits until it has ended.
    pub claude: Option<i32>,
    /// Folders other tasks still work in.
    pub busy: Vec<PathBuf>,
    /// The transcripts of the other cards. Work one of them names belongs to that card.
    pub others: Vec<PathBuf>,
    pub open: Vec<PathBuf>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub done: Vec<String>,
    pub kept: Vec<String>,
    /// The part of `kept` worth a question: this task's own work that is on no remote and that no
    /// other card names. The rest stays where it is without a word.
    pub ask: Vec<String>,
}

/// /tmp entries of Claude Code and the desktop session. A task can name them but never owns them.
const SYSTEM_TMP: &[&str] = &["claude", "tmux-", "systemd-", "ssh-", "pulse-", "snap-", "nvim", "hypr"];
const GIT_WAIT: Duration = Duration::from_secs(60);
const BUILD_UNUSED: Duration = Duration::from_secs(3 * 86_400);
const BUILD_DEPTH: usize = 4;

/// The processes this task's turns started and that still run. The runner gives Claude Code
/// `DISPATCH_TASK`, and every command inherits it, also after `nohup`, `setsid` or `&` moved it
/// out of Claude Code's process tree. Dispatch windows and Claude Code itself stay out.
fn tagged(id: u64) -> Vec<Proc> {
    let tag = format!("DISPATCH_TASK={id}");
    procs()
        .into_values()
        .filter(|p| !p.comm_is(&["soroi-dispatch", "claude"]))
        .filter(|p| {
            std::fs::read(format!("/proc/{}/environ", p.pid))
                .is_ok_and(|e| e.split(|b| *b == 0).any(|v| v == tag.as_bytes()))
        })
        .map(|p| Proc { pid: p.pid, start: p.start, cmd: p.cmd })
        .collect()
}

pub fn run(job: &Job) -> Report {
    let mut r = Report::default();
    let until = Instant::now() + Duration::from_secs(5);
    while job.claude.is_some_and(|p| stat(p).is_some()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    let made = job
        .transcript
        .as_deref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| made(&crate::cleanup::tools(&t), &job.cwd))
        .unwrap_or_default();
    let repos = repos(&made, &job.cwd);
    let ends: Vec<(PathBuf, PathBuf)> =
        made.ends.iter().filter_map(|(dir, end)| Some((main_of(dir)?, end.clone()))).collect();
    let worktrees: Vec<(PathBuf, Wt)> = repos
        .iter()
        .flat_map(|repo| worktrees_of(repo).into_iter().skip(1).map(move |w| (repo.clone(), w)))
        .filter(|(repo, w)| made.owns(&w.path, repo, &ends))
        .collect();
    let tmp: Vec<PathBuf> = made.tmp.iter().filter(|p| born_after(p, job.created)).cloned().collect();
    let places: Vec<&Path> = worktrees.iter().map(|(_, w)| w.path.as_path()).chain(tmp.iter().map(PathBuf::as_path)).collect();
    stop(job, &places, &mut r);

    let users = users();
    let mut fetched: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut branches: Vec<(PathBuf, String)> = Vec::new();
    let mut held: Vec<String> = Vec::new();
    for (repo, w) in &worktrees {
        let shown = place(&w.path);
        if !w.path.exists() {
            git(repo, &["worktree", "prune"]);
        } else if job.busy.iter().any(|b| b.starts_with(&w.path)) {
            r.kept.push(format!("worktree {shown}: another task works in it"));
            held.extend(w.branch.clone());
            continue;
        } else if let Some(u) = users.iter().find(|u| u.paths.iter().any(|p| p.starts_with(&w.path))) {
            r.kept.push(format!("worktree {shown}: `{}` (pid {}) runs in it", u.cmd, u.pid));
            held.extend(w.branch.clone());
            continue;
        } else {
            let head = w.branch.clone().unwrap_or_else(|| w.head.clone());
            let Some(base) = fetched.entry(repo.clone()).or_insert_with(|| fetch(repo)).clone() else {
                r.kept.push(format!("worktree {shown}: cannot fetch origin to check it is merged"));
                held.extend(w.branch.clone());
                continue;
            };
            if !merged(repo, &head, &base) {
                let msg = format!("worktree {shown}: {head} has work that is not on {base}");
                if (!clean(&w.path) || !on_remote(repo, &head)) && !claimed(job, &[place_key(&w.path), head.clone()]) {
                    r.ask.push(format!("{msg}, and it is not pushed"));
                }
                r.kept.push(msg);
                held.extend(w.branch.clone());
                continue;
            }
            if !clean(&w.path) {
                let msg = format!("Dispatch cleanup of #{}: {head}", job.id);
                if git(&w.path, &["stash", "push", "-u", "-m", &msg]).is_none() {
                    r.kept.push(format!("worktree {shown}: cannot stash its uncommitted changes"));
                    held.extend(w.branch.clone());
                    continue;
                }
                r.done.push(format!("stashed uncommitted changes of {head} as \"{msg}\""));
            }
            if git(repo, &["worktree", "remove", "--force", &w.path.to_string_lossy()]).is_none() {
                r.kept.push(format!("worktree {shown}: git worktree remove failed"));
                held.extend(w.branch.clone());
                continue;
            }
            r.done.push(format!("removed worktree {shown}"));
        }
        if let Some(b) = &w.branch
            && made.made_branch(b)
        {
            branches.push((repo.clone(), b.clone()));
        }
    }
    for (dir, b) in &made.branches {
        let Some(repo) = main_of(dir) else { continue };
        if !held.contains(b) && !branches.iter().any(|(r, x)| *r == repo && x == b) {
            branches.push((repo, b.clone()));
        }
    }
    for (repo, b) in branches {
        let Some(base) = fetched.entry(repo.clone()).or_insert_with(|| fetch(&repo)).clone() else {
            r.kept.push(format!("branch {b}: cannot fetch origin to check it is merged"));
            continue;
        };
        if base.strip_prefix("origin/") == Some(b.as_str()) {
            continue;
        }
        if has_ref(&repo, &format!("refs/heads/{b}")) {
            if let Some(w) = worktrees_of(&repo).into_iter().find(|w| w.branch.as_deref() == Some(b.as_str())) {
                r.kept.push(format!("branch {b}: checked out in {}", crate::format::tilde(&w.path)));
                continue;
            }
            if !merged(&repo, &b, &base) {
                let msg = format!("branch {b}: has work that is not on {base}");
                if !on_remote(&repo, &b) && !claimed(job, std::slice::from_ref(&b)) {
                    r.ask.push(format!("{msg}, and it is not pushed"));
                }
                r.kept.push(msg);
                continue;
            }
            git(&repo, &["branch", "-D", &b]);
            r.done.push(format!("deleted branch {b}"));
        }
        let remote = format!("refs/remotes/origin/{b}");
        if has_ref(&repo, &remote) {
            if !merged(&repo, &remote, &base) {
                r.kept.push(format!("branch origin/{b}: has work that is not on {base}"));
            } else if git_wait(&repo, &["push", "-q", "origin", "--delete", &b]).is_some() {
                r.done.push(format!("deleted branch origin/{b}"));
            } else {
                r.kept.push(format!("branch origin/{b}: push --delete failed"));
            }
        }
    }
    for p in tmp {
        let repo = repos.iter().chain(worktrees.iter().map(|(_, w)| &w.path)).find(|r| r.starts_with(&p) && r.exists());
        if let Some(repo) = repo {
            r.kept.push(format!("{}: holds the git repository {}", p.display(), crate::format::tilde(repo)));
            continue;
        }
        if p.join(".git").exists() && !pushed(&p) {
            r.kept.push(format!("{}: a git clone with work that is not pushed", p.display()));
            continue;
        }
        if let Some(u) = users.iter().find(|u| u.paths.iter().any(|x| x.starts_with(&p))) {
            r.kept.push(format!("{}: `{}` (pid {}) uses it", p.display(), u.cmd, u.pid));
            continue;
        }
        let dir = std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir());
        let gone = if dir { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        match gone {
            Ok(()) => r.done.push(format!("deleted {}", p.display())),
            Err(e) => r.kept.push(format!("{}: {e}", p.display())),
        }
    }
    clean_builds(job, &repos, &made.caches, &mut r);
    r
}

fn clean_builds(job: &Job, repos: &[PathBuf], caches: &[PathBuf], r: &mut Report) {
    let old = SystemTime::now() - BUILD_UNUSED;
    let mut freed: Vec<(PathBuf, u64)> = Vec::new();
    for w in repos.iter().flat_map(|repo| worktrees_of(repo)) {
        freed.extend(builds(&w.path, BUILD_DEPTH).into_iter().map(|b| (b.clone(), trim(&b, old))));
    }
    for c in caches {
        let found = builds(c, BUILD_DEPTH);
        if found.is_empty() {
            continue;
        }
        let name = format!(".cache/{}", c.file_name().unwrap_or_default().to_string_lossy());
        let shared = names(&job.open, &[name]);
        let users = users();
        for b in found {
            let used = shared || users.iter().any(|u| u.paths.iter().any(|p| p.starts_with(&b)));
            let size = if used { trim(&b, old) } else { remove_build(&b) };
            freed.push((b, size));
        }
    }
    for (b, size) in freed.into_iter().filter(|(_, size)| *size >= 1 << 20) {
        r.done.push(format!("deleted {} MB of Rust build files in {}", size >> 20, crate::format::tilde(&b)));
    }
}

fn builds(dir: &Path, depth: usize) -> Vec<PathBuf> {
    if dir.join("CACHEDIR.TAG").is_file() && dir.join(".rustc_info.json").is_file() {
        return vec![dir.to_path_buf()];
    }
    if depth == 0 {
        return Vec::new();
    }
    entries(dir)
        .into_iter()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| ![".git", ".claude", "node_modules"].iter().any(|s| e.file_name() == *s))
        .flat_map(|e| builds(&e.path(), depth - 1))
        .collect()
}

fn entries(dir: &Path) -> Vec<std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().collect()
}

fn lock(profile: &Path) -> Option<Vec<File>> {
    entries(profile)
        .into_iter()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".cargo-"))
        .map(|e| File::open(e.path()).ok().filter(|f| f.try_lock().is_ok()))
        .collect()
}

fn profiles(build: &Path) -> Vec<PathBuf> {
    let dirs = |d: &Path| entries(d).into_iter().map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>();
    let top = dirs(build);
    let nested: Vec<PathBuf> = top.iter().filter(|p| !p.join(".cargo-lock").exists()).flat_map(|p| dirs(p)).collect();
    top.into_iter().chain(nested).filter(|p| p.join(".cargo-lock").exists()).collect()
}

fn remove_build(build: &Path) -> u64 {
    let Some(_locks) = profiles(build).iter().map(|p| lock(p)).collect::<Option<Vec<_>>>() else { return 0 };
    let size = usage(build).1;
    if std::fs::remove_dir_all(build).is_ok() { size } else { 0 }
}

/// Deletes what Cargo has not used since `old`. Cargo reads the fingerprint of every unit of a build,
/// so the files of one unit count as used together, by the hash in their names.
fn trim(build: &Path, old: SystemTime) -> u64 {
    let mut freed = 0;
    for profile in profiles(build) {
        let Some(_locks) = lock(&profile) else { continue };
        let mut units: HashMap<String, (SystemTime, u64, Vec<PathBuf>)> = HashMap::new();
        for dir in [".fingerprint", "build", "deps", "examples", "incremental"] {
            for e in entries(&profile.join(dir)) {
                let name = e.file_name().to_string_lossy().into_owned();
                let (used, size) = usage(&e.path());
                let unit = units.entry(unit_of(&name).unwrap_or(name)).or_insert((used, 0, Vec::new()));
                unit.0 = unit.0.max(used);
                unit.1 += size;
                unit.2.push(e.path());
            }
        }
        for (used, size, paths) in units.into_values() {
            if used >= old {
                continue;
            }
            freed += size;
            for p in paths {
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
    freed
}

fn unit_of(name: &str) -> Option<String> {
    name.split(['-', '.']).find(|p| p.len() == 16 && p.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_string)
}

fn usage(p: &Path) -> (SystemTime, u64) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return (SystemTime::now(), 0) };
    let changed = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if m.is_dir() {
        return entries(p).iter().map(|e| usage(&e.path())).fold((changed, 0), |a, b| (a.0.max(b.0), a.1 + b.1));
    }
    let size = if m.nlink() > 1 { 0 } else { m.blocks() * 512 };
    (changed.max(m.accessed().unwrap_or(changed)), size)
}

/// Stops the saved processes that serve a port or run in a place this cleanup removes.
/// The rest of them may be something the task started for you, so they stay.
fn stop(job: &Job, places: &[&Path], r: &mut Report) {
    let mut mine = tagged(job.id);
    // Parents first, so a server and its own children count as one.
    mine.sort_by_key(|p| p.start);
    let live: Vec<&Proc> = mine.iter().filter(|p| alive(p)).collect();
    if live.is_empty() {
        return;
    }
    let ports = listening();
    let all = procs();
    let kids = children(&all);
    let mut kill: Vec<i32> = Vec::new();
    for p in &live {
        if kill.contains(&p.pid) {
            continue;
        }
        let port = ports.get(&p.pid);
        let inside = paths_of(p.pid).iter().any(|x| places.iter().any(|w| x.starts_with(w)));
        if port.is_none() && !inside {
            continue;
        }
        let mut stack = vec![p.pid];
        while let Some(x) = stack.pop() {
            if !kill.contains(&x) {
                kill.push(x);
                stack.extend(kids.get(&x).into_iter().flatten());
            }
        }
        match port {
            Some(port) => r.done.push(format!("stopped `{}` on :{port}", cut(&p.cmd, 80))),
            None => r.done.push(format!("stopped `{}`", cut(&p.cmd, 80))),
        }
    }
    // The tagged parents of a stopped server, like `pnpm dev` above `vite`, go with it.
    for p in &live {
        if !kill.contains(&p.pid) && kill.iter().any(|k| is_under(&all, *k, p.pid)) {
            kill.push(p.pid);
        }
    }
    signal(&kill, libc::SIGTERM);
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until && kill.iter().any(|p| stat(*p).is_some()) {
        std::thread::sleep(Duration::from_millis(100));
    }
    for p in live.iter().filter(|p| !kill.contains(&p.pid) && alive(p)) {
        r.kept.push(format!("`{}` (pid {}) still runs", cut(&p.cmd, 80), p.pid));
    }
    kill.retain(|p| stat(*p).is_some());
    signal(&kill, libc::SIGKILL);
}

fn is_under(all: &HashMap<i32, P>, pid: i32, ancestor: i32) -> bool {
    let mut p = pid;
    for _ in 0..64 {
        match all.get(&p) {
            Some(x) if x.ppid == ancestor => return true,
            Some(x) if x.ppid > 1 => p = x.ppid,
            _ => return false,
        }
    }
    false
}

fn signal(pids: &[i32], sig: i32) {
    for p in pids {
        // SAFETY: kill(2) only sends a signal to the given pid.
        unsafe {
            libc::kill(*p, sig);
        }
    }
}

/// What a task's tool calls made, read from its transcript.
#[derive(Debug, Default, PartialEq)]
pub struct Made {
    /// Worktree folders, as full paths.
    pub worktrees: Vec<PathBuf>,
    /// Worktree folders known only by their end, like `.claude/worktrees/x`, with the folder of
    /// the command that made them.
    pub ends: Vec<(PathBuf, PathBuf)>,
    /// New branches, with the folder of the command that made them.
    pub branches: Vec<(PathBuf, String)>,
    /// Folders the commands ran in, to find the repositories.
    pub dirs: Vec<PathBuf>,
    /// Entries right under /tmp.
    pub tmp: Vec<PathBuf>,
    /// Entries right under ~/.cache.
    pub caches: Vec<PathBuf>,
}

impl Made {
    /// `ends` gives each end with the main worktree of its repository.
    fn owns(&self, path: &Path, repo: &Path, ends: &[(PathBuf, PathBuf)]) -> bool {
        self.worktrees.iter().any(|w| w == path) || ends.iter().any(|(r, e)| r == repo && path.ends_with(e))
    }

    fn made_branch(&self, b: &str) -> bool {
        self.branches.iter().any(|(_, x)| x == b)
    }
}

pub fn made(tools: &[(String, Value)], cwd: &Path) -> Made {
    let mut m = Made::default();
    let mut here = cwd.to_path_buf();
    for (name, input) in tools {
        let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        match name.as_str() {
            "Bash" => bash(&s("command"), &mut here, &mut m),
            "EnterWorktree" => {
                let n = s("name");
                if !n.is_empty() {
                    push(&mut m.ends, (here.clone(), Path::new(".claude/worktrees").join(n)));
                }
            }
            "Write" | "Edit" => tmp_paths(&s("file_path"), &mut m.tmp),
            _ => {}
        }
    }
    m
}

fn bash(cmd: &str, here: &mut PathBuf, m: &mut Made) {
    tmp_paths(cmd, &mut m.tmp);
    cache_paths(cmd, &mut m.caches);
    for seg in cmd.split(['\n', ';', '|', '&', '(', ')']) {
        let w = words(seg);
        let w: Vec<&str> = w.iter().map(String::as_str).collect();
        match w.as_slice() {
            ["cd", dir, ..] => {
                *here = resolve(here, dir);
                push(&mut m.dirs, here.clone());
            }
            ["git", rest @ ..] => {
                let (dir, rest) = match rest {
                    ["-C", d, rest @ ..] => (resolve(here, d), rest),
                    _ => (here.clone(), rest),
                };
                push(&mut m.dirs, dir.clone());
                match rest {
                    ["worktree", "add", args @ ..] => {
                        let mut it = args.iter();
                        let mut path = None;
                        while let Some(a) = it.next() {
                            match *a {
                                "-b" | "-B" => {
                                    if let Some(b) = it.next() {
                                        push(&mut m.branches, (dir.clone(), b.to_string()));
                                    }
                                }
                                "--reason" => {
                                    it.next();
                                }
                                a if a.starts_with('-') => {}
                                a if path.is_none() => path = Some(a),
                                _ => {}
                            }
                        }
                        if let Some(p) = path.filter(|p| !p.contains(['$', '`', '*'])) {
                            let full = resolve(&dir, p);
                            push(&mut m.worktrees, full);
                            if !p.starts_with(['/', '~']) {
                                push(&mut m.ends, (dir.clone(), PathBuf::from(p.trim_start_matches("./"))));
                            }
                        }
                    }
                    ["checkout", "-b" | "-B", b, ..] | ["switch", "-c" | "-C", b, ..] => {
                        push(&mut m.branches, (dir.clone(), b.to_string()));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Splits a shell command into words. Quotes group words; nothing else is expanded.
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn resolve(here: &Path, p: &str) -> PathBuf {
    let p = match p.strip_prefix('~') {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest.trim_start_matches('/')),
        None => PathBuf::from(p),
    };
    let joined = here.join(p);
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Adds every `/tmp/<name>` the text names, by its top entry.
fn tmp_paths(text: &str, out: &mut Vec<PathBuf>) {
    for (i, _) in text.match_indices("/tmp/") {
        if i > 0 && !text[..i].ends_with([' ', '=', '"', '\'', '>', '<', '(', '\n', '\t', ':']) {
            continue;
        }
        let name: String = text[i + 5..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        let glob = text[i + 5 + name.len()..].starts_with(['*', '?', '[', '{', '$']);
        let system = SYSTEM_TMP.iter().any(|s| name.starts_with(s));
        if !name.is_empty() && !name.starts_with('.') && !glob && !system {
            push(out, Path::new("/tmp").join(name));
        }
    }
}

fn cache_paths(text: &str, out: &mut Vec<PathBuf>) {
    let home = dirs::home_dir().unwrap_or_default();
    for (i, slash) in text.match_indices("/.cache/") {
        if !["~", "$HOME", "${HOME}", &*home.to_string_lossy()].iter().any(|h| text[..i].ends_with(h)) {
            continue;
        }
        let rest = &text[i + slash.len()..];
        let name: String =
            rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
        if !name.is_empty() && !name.starts_with('.') && !rest[name.len()..].starts_with(['*', '?', '[', '{', '$']) {
            push(out, home.join(".cache").join(name));
        }
    }
}

fn push<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}

fn born_after(p: &Path, created: i64) -> bool {
    std::fs::symlink_metadata(p)
        .and_then(|m| m.created())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|d| d.as_secs() as i64 >= created - 60)
}

/// The repositories the task worked in, by their main worktree.
fn repos(made: &Made, cwd: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<&Path> = vec![cwd];
    dirs.extend(made.dirs.iter().map(PathBuf::as_path));
    dirs.extend(made.worktrees.iter().filter_map(|w| w.parent()));
    for d in dirs {
        if let Some(main) = main_of(d) {
            push(&mut out, main);
        }
    }
    out
}

/// The main worktree of the repository a folder is in. A removed folder counts by its nearest parent.
fn main_of(dir: &Path) -> Option<PathBuf> {
    let d = dir.ancestors().find(|a| a.is_dir())?;
    git(d, &["worktree", "list", "--porcelain"])?.lines().next()?.strip_prefix("worktree ").map(PathBuf::from)
}

/// The linked git worktrees a task made or worked in, oldest first. Reads the folders its main
/// session was in and its `git worktree add` and EnterWorktree calls. Removed worktrees stay out.
pub fn worktrees(text: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = Vec::new();
    // Every transcript line has a cwd and they can be tens of MB, so the lines are not parsed.
    for l in text.lines().filter(|l| !l.contains("\"isSidechain\":true")) {
        let Some(rest) = l.split_once("\"cwd\":\"").map(|(_, r)| r) else { continue };
        if let Some((dir, _)) = rest.split_once('"').filter(|(d, _)| !d.contains('\\')) {
            push(&mut places, PathBuf::from(dir));
        }
    }
    let made = made(&crate::cleanup::tools(text), cwd);
    places.extend(made.worktrees);
    places.extend(made.ends.iter().filter_map(|(dir, end)| Some(main_of(dir)?.join(end))));
    let mut out = Vec::new();
    for p in places.iter().filter_map(|p| p.ancestors().find(|a| a.is_dir())) {
        let Some(top) = git(p, &["rev-parse", "--show-toplevel"]).map(|s| PathBuf::from(s.trim())) else { continue };
        if main_of(&top).is_some_and(|m| m != top) {
            push(&mut out, top);
        }
    }
    out
}

#[derive(Debug)]
struct Wt {
    path: PathBuf,
    head: String,
    branch: Option<String>,
}

fn worktrees_of(repo: &Path) -> Vec<Wt> {
    let text = git(repo, &["worktree", "list", "--porcelain"]).unwrap_or_default();
    text.split("\n\n")
        .filter_map(|b| {
            let mut w = Wt { path: PathBuf::new(), head: String::new(), branch: None };
            for l in b.lines() {
                if let Some(p) = l.strip_prefix("worktree ") {
                    w.path = PathBuf::from(p);
                } else if let Some(h) = l.strip_prefix("HEAD ") {
                    w.head = h.to_string();
                } else if let Some(b) = l.strip_prefix("branch refs/heads/") {
                    w.branch = Some(b.to_string());
                }
            }
            (!w.path.as_os_str().is_empty()).then_some(w)
        })
        .collect()
}

/// Fetches origin and gives its default branch, like `origin/main`. None when that fails.
fn fetch(repo: &Path) -> Option<String> {
    git_wait(repo, &["fetch", "-q", "--prune", "origin"])?;
    default_branch(repo)
}

fn default_branch(repo: &Path) -> Option<String> {
    git(repo, &["rev-parse", "--abbrev-ref", "origin/HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| s.starts_with("origin/") && s != "origin/HEAD")
        .or_else(|| ["origin/main", "origin/master"].into_iter().find(|b| has_ref(repo, b)).map(str::to_string))
}

/// True when `rev` adds nothing to `base`: it is in its history, or merging it changes no file
/// (a squash merge or a cherry-pick).
fn merged(repo: &Path, rev: &str, base: &str) -> bool {
    if git(repo, &["merge-base", "--is-ancestor", rev, base]).is_some() {
        return true;
    }
    let tree = git(repo, &["merge-tree", "--write-tree", base, rev]);
    let base_tree = git(repo, &["rev-parse", &format!("{base}^{{tree}}")]);
    match (tree, base_tree) {
        (Some(t), Some(b)) => t.lines().next().map(str::trim) == Some(b.trim()),
        _ => false,
    }
}

/// True when a clone has no uncommitted changes and no commits that are on no remote.
fn pushed(repo: &Path) -> bool {
    git(repo, &["status", "--porcelain"]).is_some_and(|s| s.trim().is_empty())
        && git(repo, &["log", "--oneline", "--branches", "--not", "--remotes"]).is_some_and(|s| s.trim().is_empty())
}

pub fn diff_base(worktree: &Path) -> Option<String> {
    let head = git(worktree, &["rev-parse", "HEAD"])?;
    let base =
        default_branch(worktree).and_then(|b| git(worktree, &["merge-base", "HEAD", &b])).unwrap_or(head.clone());
    (base != head || !clean(worktree)).then(|| base.trim().to_string())
}

fn clean(dir: &Path) -> bool {
    git(dir, &["status", "--porcelain"]).is_some_and(|s| s.trim().is_empty())
}

/// True when every commit of `rev` is on some remote branch, so leaving it loses nothing.
fn on_remote(repo: &Path, rev: &str) -> bool {
    git(repo, &["log", "--oneline", rev, "--not", "--remotes"]).is_some_and(|s| s.trim().is_empty())
}

fn place_key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// True when another card's transcript names one of these, like a worktree path or a branch.
/// That card works on it, so this cleanup leaves it to that card.
fn claimed(job: &Job, needles: &[String]) -> bool {
    names(&job.others, needles)
}

fn names(transcripts: &[PathBuf], needles: &[String]) -> bool {
    transcripts
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .any(|t| needles.iter().any(|n| t.contains(n.as_str())))
}

fn has_ref(repo: &Path, r: &str) -> bool {
    git(repo, &["rev-parse", "--verify", "-q", r]).is_some()
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Like `git`, for commands that use the network. Gives up after a minute.
fn git_wait(dir: &Path, args: &[&str]) -> Option<()> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let until = Instant::now() + GIT_WAIT;
    loop {
        if let Some(s) = child.try_wait().ok()? {
            return s.success().then_some(());
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

struct P {
    pid: i32,
    ppid: i32,
    start: u64,
    comm: String,
    cmd: String,
}

impl P {
    fn comm_is(&self, names: &[&str]) -> bool {
        names.contains(&self.comm.as_str())
    }
}

fn alive(p: &Proc) -> bool {
    stat(p.pid).is_some_and(|s| s.start == p.start)
}

fn stat(pid: i32) -> Option<P> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (open, close) = (s.find('(')?, s.rfind(')')?);
    let comm = s[open + 1..close].to_string();
    let f: Vec<&str> = s[close + 2..].split(' ').collect();
    if matches!(f.first(), Some(&"Z" | &"X")) {
        return None;
    }
    // Fields after the name start at field 3 (state); ppid is 4, starttime 22.
    let ppid = f.get(1)?.parse().ok()?;
    let start = f.get(19)?.parse().ok()?;
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim().to_string())
        .unwrap_or_default();
    Some(P { pid, ppid, start, comm, cmd: cut(&cmd, 300) })
}

fn procs() -> HashMap<i32, P> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(stat)
        .map(|p| (p.pid, p))
        .collect()
}

fn children(all: &HashMap<i32, P>) -> HashMap<i32, Vec<i32>> {
    let mut m: HashMap<i32, Vec<i32>> = HashMap::new();
    for p in all.values() {
        m.entry(p.ppid).or_default().push(p.pid);
    }
    m
}

/// The working folder, the program file and the open files of a process.
fn paths_of(pid: i32) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        ["cwd", "exe"].iter().filter_map(|k| std::fs::read_link(format!("/proc/{pid}/{k}")).ok()).collect();
    for e in std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten() {
        if let Ok(l) = std::fs::read_link(e.path())
            && l.is_absolute()
        {
            out.push(l);
        }
    }
    out
}

struct User {
    pid: i32,
    cmd: String,
    paths: Vec<PathBuf>,
}

/// Every process of this user with the folders and files it uses.
fn users() -> Vec<User> {
    let me = std::process::id() as i32;
    procs()
        .into_values()
        .filter(|p| p.pid != me)
        .map(|p| User { pid: p.pid, cmd: cut(&p.cmd, 80), paths: paths_of(p.pid) })
        .filter(|u| !u.paths.is_empty())
        .collect()
}

/// Pids that listen on a TCP port, with the first port.
fn listening() -> HashMap<i32, u16> {
    let mut inodes: HashMap<u64, u16> = HashMap::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for l in std::fs::read_to_string(f).unwrap_or_default().lines().skip(1) {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.get(3) != Some(&"0A") {
                continue;
            }
            let port = c.get(1).and_then(|a| a.rsplit(':').next()).and_then(|p| u16::from_str_radix(p, 16).ok());
            if let (Some(port), Some(inode)) = (port, c.get(9).and_then(|i| i.parse().ok())) {
                inodes.insert(inode, port);
            }
        }
    }
    let mut out = HashMap::new();
    for pid in procs().into_keys() {
        for e in std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten() {
            let l = std::fs::read_link(e.path()).unwrap_or_default();
            let inode = l.to_str().and_then(|s| s.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok());
            if let Some(port) = inode.and_then(|i| inodes.get(&i)) {
                out.entry(pid).or_insert(*port);
            }
        }
    }
    out
}

/// A worktree by its name and the folder it is in, like `y in ~/Code/app/.claude/worktrees`.
fn place(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{name} in {}", p.parent().map(crate::format::tilde).unwrap_or_default())
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash(c: &str) -> (String, Value) {
        ("Bash".into(), json!({ "command": c }))
    }

    #[test]
    fn reads_worktrees_branches_and_tmp() {
        let tools = vec![
            bash("cd /code/app && git worktree add -q .claude/worktrees/fix -b fix origin/main"),
            bash("git -C /code/other worktree add ../other-wt -B other"),
            bash("cd /code/app/.claude/worktrees/fix && git checkout -b fix-2"),
            bash("pnpm dev > /tmp/fix-dev.log 2>&1; ls /tmp/a*; cat ~/x/tmp/no /tmp/claude-1000/x"),
            bash("git worktree add \"$r/$T\""),
            ("Write".into(), json!({ "file_path": "/tmp/harness/run.sh" })),
            ("EnterWorktree".into(), json!({ "name": "side" })),
        ];
        let m = made(&tools, Path::new("/code"));
        assert_eq!(
            m.worktrees,
            vec![PathBuf::from("/code/app/.claude/worktrees/fix"), PathBuf::from("/code/other-wt")]
        );
        let ends: Vec<&Path> = m.ends.iter().map(|(_, e)| e.as_path()).collect();
        assert_eq!(ends, vec![Path::new(".claude/worktrees/fix"), Path::new("../other-wt"), Path::new(".claude/worktrees/side")]);
        assert_eq!(m.ends[2].0, PathBuf::from("/code/app/.claude/worktrees/fix"));
        let names: Vec<&str> = m.branches.iter().map(|(_, b)| b.as_str()).collect();
        assert_eq!(names, vec!["fix", "other", "fix-2"]);
        assert_eq!(m.branches[2].0, PathBuf::from("/code/app/.claude/worktrees/fix"));
        assert_eq!(m.tmp, vec![PathBuf::from("/tmp/fix-dev.log"), PathBuf::from("/tmp/harness")]);
        assert!(m.dirs.contains(&PathBuf::from("/code/app/.claude/worktrees/fix")));
        let repo = Path::new("/code/app");
        let ends = vec![(repo.to_path_buf(), PathBuf::from(".claude/worktrees/side"))];
        assert!(m.owns(Path::new("/code/app/.claude/worktrees/side"), repo, &ends));
        assert!(!m.owns(Path::new("/code/b/.claude/worktrees/side"), Path::new("/code/b"), &ends));
    }

    #[test]
    fn splits_words() {
        assert_eq!(words(r#"git commit -m "a b" 'c'"#), vec!["git", "commit", "-m", "a b", "c"]);
        assert_eq!(resolve(Path::new("/a/b"), "../c/./d"), PathBuf::from("/a/c/d"));
    }

    fn sh(dir: &Path, c: &str) {
        let ok = Command::new("sh").arg("-c").arg(c).current_dir(dir).output().unwrap();
        assert!(ok.status.success(), "{c}: {}", String::from_utf8_lossy(&ok.stderr));
    }

    /// A repo with an origin, a merged worktree, a squash-merged branch, an unmerged worktree
    /// and a server that runs in the merged worktree.
    #[test]
    fn removes_only_merged_work() {
        let root = std::env::temp_dir().join(format!("dispatch-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let g = "git -c user.name=t -c user.email=t@t -c commit.gpgsign=false";
        sh(&root, "git init -q --bare -b main origin.git && git clone -q origin.git app 2>/dev/null");
        let app = root.join("app");
        sh(&app, &format!("{g} commit -q --allow-empty -m init && git push -q origin main"));
        sh(&app, "git remote set-head origin main");
        sh(&app, &format!("git worktree add -q wt/done -b done && cd wt/done && echo a > a && git add a && {g} commit -q -m a"));
        sh(&app, &format!("git worktree add -q wt/squash -b squash && cd wt/squash && echo b > b && git add b && {g} commit -q -m b1 && echo c > c && git add c && {g} commit -q -m b2 && git push -q origin squash"));
        sh(&app, &format!("git worktree add -q wt/open -b open && cd wt/open && echo d > d && git add d && {g} commit -q -m d"));
        sh(&app, &format!("git merge -q done && git checkout -q squash -- b c && {g} commit -q -m squashed && git push -q origin main"));
        sh(&app, "echo junk > wt/done/junk");
        let tmp = PathBuf::from(format!("/tmp/dispatch-sweep-tmp-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut server =
            Command::new("sleep").arg("60").env("DISPATCH_TASK", "9").current_dir(app.join("wt/done")).spawn().unwrap();

        let transcript = root.join("t.jsonl");
        let line = |c: &str| {
            json!({ "type": "assistant", "message": { "content": [
                { "type": "tool_use", "name": "Bash", "input": { "command": c } }] } })
            .to_string()
        };
        let lines = [
            line(&format!("cd {} && git worktree add -q wt/done -b done", app.display())),
            line("git worktree add -q wt/squash -b squash"),
            line("git worktree add -q wt/open -b open"),
            line(&format!("ls {}", tmp.display())),
        ];
        std::fs::write(&transcript, lines.join("\n")).unwrap();
        let job = Job {
            id: 9,
            cwd: root.clone(),
            created: crate::format::now() - 60,
            transcript: Some(transcript),
            claude: None,
            busy: vec![],
            others: vec![],
            open: vec![],
        };
        let r = run(&job);
        let _ = server.wait();
        assert!(!app.join("wt/done").exists(), "{r:?}");
        assert!(!app.join("wt/squash").exists(), "{r:?}");
        assert!(app.join("wt/open").exists(), "{r:?}");
        assert!(!tmp.exists());
        assert!(r.kept.iter().any(|k| k.contains(": holds the git repository")), "{r:?}");
        assert!(!has_ref(&app, "refs/heads/done") && !has_ref(&app, "refs/heads/squash"));
        assert!(!has_ref(&root.join("origin.git"), "refs/heads/squash"));
        assert!(has_ref(&app, "refs/heads/open"));
        assert!(r.done.iter().any(|d| d == "stopped `sleep 60`"), "{r:?}");
        assert!(r.done.iter().any(|d| d.starts_with("stashed uncommitted changes of done")), "{r:?}");
        assert!(r.kept.iter().any(|k| k.starts_with("worktree open in ") && k.ends_with("wt: open has work that is not on origin/main")), "{r:?}");
        assert!(!r.kept.iter().any(|k| k.starts_with("branch open")), "{r:?}");
        assert_eq!(r.ask.len(), 1, "{r:?}");
        assert!(r.ask[0].starts_with("worktree open in ") && r.ask[0].ends_with(", and it is not pushed"), "{r:?}");

        // Another card that names the worktree owns it, so this cleanup asks nothing.
        let other = root.join("other.jsonl");
        std::fs::write(&other, format!("cd {}", app.join("wt/open").display())).unwrap();
        let r = run(&Job { others: vec![other], ..job.clone() });
        assert!(r.ask.is_empty() && r.kept.iter().any(|k| k.starts_with("worktree open in ")), "{r:?}");

        // Pushed work is safe on origin, so it stays without a question.
        sh(&app.join("wt/open"), "git push -q origin open");
        let r = run(&job);
        assert!(r.ask.is_empty() && app.join("wt/open").exists(), "{r:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deletes_unused_rust_build_files() {
        let root = std::env::temp_dir().join(format!("dispatch-builds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("app/src-tauri/target");
        let debug = target.join("debug");
        let now = SystemTime::now();
        let file = |p: &str, days: u64| {
            let p = debug.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, vec![1; 8192]).unwrap();
            let at = now - Duration::from_secs(days * 86_400);
            let times = std::fs::FileTimes::new().set_accessed(at).set_modified(at);
            File::options().write(true).open(&p).unwrap().set_times(times).unwrap();
        };
        file(".cargo-lock", 9);
        file("app", 9);
        file("deps/libold-00000000000000aa.rlib", 9);
        file("deps/libused-00000000000000bb.rlib", 9);
        file(".fingerprint/used-00000000000000bb/lib-used", 0);
        std::fs::write(target.join("CACHEDIR.TAG"), "").unwrap();
        assert!(builds(&root, 4).is_empty());
        std::fs::write(target.join(".rustc_info.json"), "").unwrap();
        assert_eq!(builds(&root, 4), vec![target.clone()]);

        let old = now - BUILD_UNUSED;
        let held = File::open(debug.join(".cargo-lock")).unwrap();
        held.lock().unwrap();
        assert_eq!((trim(&target, old), remove_build(&target)), (0, 0));
        drop(held);
        assert_eq!(trim(&target, old), 8192);
        assert!(!debug.join("deps/libold-00000000000000aa.rlib").exists());
        assert!(debug.join("deps/libused-00000000000000bb.rlib").exists() && debug.join("app").exists());
        assert!(remove_build(&target) > 0 && !target.exists());
        let _ = std::fs::remove_dir_all(&root);

        let mut caches = Vec::new();
        cache_paths("CARGO_TARGET_DIR=$HOME/.cache/nib-target cargo build; ls ~/.cache/*; cat /x/.cache/y", &mut caches);
        assert_eq!(caches, vec![dirs::home_dir().unwrap().join(".cache/nib-target")]);
    }

    /// The worktrees a chat was in and made, without the main one, a sub-agent's or a removed one.
    #[test]
    fn finds_the_chat_worktrees() {
        let root = std::env::temp_dir().join(format!("dispatch-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("app")).unwrap();
        let app = root.join("app");
        let g = "git -c user.name=t -c user.email=t@t -c commit.gpgsign=false";
        sh(&app, &format!("git init -q -b main && {g} commit -q --allow-empty -m init"));
        for w in ["a", "b", "agent", "gone"] {
            sh(&app, &format!("git worktree add -q .claude/worktrees/{w} -b {w}"));
        }
        sh(&app, "git worktree remove .claude/worktrees/gone");
        let wt = |w: &str| app.join(".claude/worktrees").join(w);
        let cwd = |d: &Path, side: bool| json!({ "type": "user", "isSidechain": side, "cwd": d }).to_string();
        let text = [
            cwd(&app, false),
            cwd(&wt("a").join("src"), false),
            cwd(&wt("agent"), true),
            cwd(&wt("gone"), false),
            json!({ "type": "assistant", "cwd": app, "message": { "content": [
                { "type": "tool_use", "name": "EnterWorktree", "input": { "name": "b" } }] } })
            .to_string(),
        ]
        .join("\n");
        assert_eq!(worktrees(&text, &app), vec![wt("a"), wt("b")]);

        let start = git(&app, &["rev-parse", "HEAD"]).map(|s| s.trim().to_string());
        sh(&app, "git update-ref refs/remotes/origin/main main");
        assert_eq!(diff_base(&wt("a")), None);
        std::fs::write(wt("a").join("new"), "").unwrap();
        assert_eq!(diff_base(&wt("a")), start);
        sh(&wt("b"), &format!("{g} commit -q --allow-empty -m work"));
        assert_eq!(diff_base(&wt("b")), start);
        let _ = std::fs::remove_dir_all(&root);
    }
}
