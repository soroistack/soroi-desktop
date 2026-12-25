//! The commands that change the repository. Each one runs git the way a person would in a terminal.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::format::count;
use crate::git::Git;
use crate::repo::{Branch, Pending, State};

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Switch(String),
    /// Makes a local branch that follows this remote one, like `origin/fix`.
    Track(String),
    Detach(String),
    NewBranch {
        name: String,
        at: String,
        switch: bool,
    },
    Fetch,
    Pull,
    /// `lease`: the commit the remote branch must still be on, for a push that replaces it.
    Push {
        branch: String,
        remote: String,
        follow: bool,
        lease: Option<String>,
    },
    /// A branch, or `@{upstream}`. Git puts the name in the message.
    Merge(String),
    Rebase(String),
    CherryPick {
        sha: String,
        merge: bool,
    },
    Stash {
        message: String,
        untracked: bool,
    },
    Apply {
        sha: String,
        drop: bool,
    },
    DropStash(String),
    Stage(Vec<String>),
    Unstage(Vec<String>),
    /// A patch with one hunk. `undo` takes it out of the staged changes.
    Hunk {
        patch: Vec<u8>,
        undo: bool,
    },
    Commit(String),
    Continue(Pending),
    Abort(Pending),
}

impl Act {
    /// What the status line says while it runs.
    pub fn doing(&self) -> &'static str {
        match self {
            Act::Switch(_) | Act::Track(_) | Act::Detach(_) => "Checking out",
            Act::NewBranch { .. } => "Making the branch",
            Act::Fetch => "Fetching",
            Act::Pull => "Pulling",
            Act::Push { .. } => "Pushing",
            Act::Merge(_) => "Merging",
            Act::Rebase(_) => "Rebasing",
            Act::CherryPick { .. } => "Cherry-picking",
            Act::Stash { .. } => "Stashing",
            Act::Apply { .. } => "Applying the stash",
            Act::DropStash(_) => "Dropping the stash",
            Act::Stage(_) | Act::Hunk { undo: false, .. } => "Staging",
            Act::Unstage(_) | Act::Hunk { .. } => "Unstaging",
            Act::Commit(_) => "Committing",
            Act::Continue(_) => "Going on",
            Act::Abort(_) => "Going back",
        }
    }

    /// Stopping git in the middle is safe only while it talks to a remote.
    pub fn can_stop(&self) -> bool {
        matches!(self, Act::Fetch | Act::Pull | Act::Push { .. })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Done. Empty for small steps that need no message.
    Done(String),
    /// Pull found new commits on both sides. The person picks merge or rebase.
    Diverged,
}

/// The remote and the branch name on it, for `origin/fix/login`.
pub fn split_remote<'a>(name: &'a str, remotes: &[String]) -> Option<(&'a str, &'a str)> {
    let fits = |r: &&String| name.strip_prefix(r.as_str()).is_some_and(|x| x.starts_with('/'));
    let r = remotes.iter().filter(fits).max_by_key(|r| r.len())?;
    Some((&name[..r.len()], &name[r.len() + 1..]))
}

/// The upstream when it is this branch on a remote. `git worktree add -b fix ... origin/main` makes `fix`
/// follow `origin/main`, and a push of `fix` must never go there.
pub fn own_upstream(b: &Branch) -> bool {
    !b.gone && b.remote != "." && !b.upstream.is_empty() && b.upstream == format!("{}/{}", b.remote, b.name)
}

/// Commits in `b` that `a` does not have, and the other way around.
pub fn apart(git: &Git, a: &str, b: &str) -> Result<(usize, usize), String> {
    let range = format!("{a}...{b}");
    let out = git.read_text(&["rev-list", "--count", "--left-right", &range, "--"])?;
    let mut n = out.split_whitespace().map(|n| n.parse().unwrap_or(0));
    let (left, right) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
    Ok((right, left))
}

/// Commits on the checked-out branch that a rebase onto `onto` rewrites, and how many of them a remote has.
pub fn rewritten(git: &Git, onto: &str) -> Result<(usize, usize), String> {
    let not = format!("^{onto}");
    let n = |extra: &[&str]| -> Result<usize, String> {
        let args = [&["rev-list", "--count", "--no-merges", "HEAD", &not], extra, &["--"]].concat();
        Ok(git.read_text(&args)?.trim().parse().unwrap_or(0))
    };
    let all = n(&[])?;
    Ok((all, all - n(&["--not", "--remotes"])?))
}

/// Commits that only a detached HEAD holds. Leaving it makes them hard to find again.
pub fn unnamed(git: &Git, s: &State) -> usize {
    if s.branch.is_some() || s.head.is_none() || s.pending.is_some() {
        return 0;
    }
    let args = ["rev-list", "--count", "HEAD", "--not", "--branches", "--tags", "--remotes", "--"];
    git.read_text(&args).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

/// Files that still have conflict markers.
pub fn with_markers(git: &Git, paths: &[String]) -> Vec<String> {
    let marked = |p: &&String| {
        std::fs::read(git.root.join(p)).is_ok_and(|b| {
            let mut lines = b.split(|c| *c == b'\n');
            lines.any(|l| l.starts_with(b"<<<<<<< ") || l.starts_with(b">>>>>>> "))
        })
    };
    paths.iter().filter(marked).cloned().collect()
}

fn stash_place(git: &Git, sha: &str) -> Result<String, String> {
    // Another program can add or drop a stash at any time, so the number is looked up right before use.
    let list = git.read_text(&["stash", "list", "--format=%H"])?;
    let i = list.lines().position(|l| l == sha).ok_or("This stash is gone. Another program dropped it.")?;
    Ok(format!("stash@{{{i}}}"))
}

fn paths_file(paths: &[String]) -> Vec<u8> {
    paths.iter().flat_map(|p| [p.as_bytes(), b"\0"].concat()).collect()
}

pub fn run(git: &Git, s: &State, act: &Act, cancel: &AtomicBool) -> Result<Outcome, String> {
    let never = AtomicBool::new(false);
    let go = |args: &[&str]| git.write(args, None, &never);
    let remote = |args: &[&str]| git.write(args, None, cancel);
    let done = |s: String| Ok(Outcome::Done(s));
    let on = s.branch.as_deref().unwrap_or("HEAD");
    const FROM_STDIN: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    match act {
        Act::Switch(name) => {
            go(&["switch", "--no-guess", name])?;
            done(format!("On {name}"))
        }
        Act::Track(remote) => {
            let (_, name) = split_remote(remote, &s.remote_names).ok_or("This branch has no remote")?;
            go(&["switch", "--track", "-c", name, &format!("refs/remotes/{remote}")])?;
            done(format!("On {name}, which follows {remote}"))
        }
        Act::Detach(sha) => {
            go(&["switch", "--detach", sha])?;
            done(format!("On commit {}", &sha[..7]))
        }
        Act::NewBranch { name, at, switch } => {
            if *switch {
                go(&["switch", "--no-track", "-c", name, at])?;
                done(format!("On the new branch {name}"))
            } else {
                go(&["branch", "--no-track", "--", name, at])?;
                done(format!("Made {name}"))
            }
        }
        Act::Fetch => {
            remote(&["fetch", "--all"])?;
            done("Fetched".into())
        }
        Act::Pull => {
            let b = s.current().filter(|b| !b.upstream.is_empty()).ok_or("This branch follows no remote branch")?;
            if b.remote != "." {
                remote(&["fetch", &b.remote])?;
            }
            let (new, own) = apart(git, "HEAD", "@{upstream}")?;
            if new == 0 {
                return done(format!("{on} is up to date"));
            }
            if own > 0 {
                return Ok(Outcome::Diverged);
            }
            go(&["merge", "--ff-only", "@{upstream}"])?;
            done(format!("Pulled {} into {on}", count(new, "commit")))
        }
        Act::Push { branch, remote: to, follow, lease } => {
            let spec = format!("refs/heads/{branch}:refs/heads/{branch}");
            let safe = lease.as_ref().map(|sha| format!("--force-with-lease=refs/heads/{branch}:{sha}"));
            let mut args = vec!["push"];
            args.extend(follow.then_some("--set-upstream"));
            args.extend(safe.as_deref());
            args.extend([to.as_str(), &spec]);
            remote(&args)?;
            done(format!("Pushed {branch} to {to}"))
        }
        Act::Merge(what) => {
            go(&["merge", "--no-edit", what])?;
            done(format!("Merged into {on}"))
        }
        Act::Rebase(onto) => {
            go(&["rebase", onto])?;
            done(format!("Rebased {on}"))
        }
        Act::CherryPick { sha, merge } => {
            let mut args = vec!["cherry-pick"];
            args.extend(merge.then_some(["-m", "1"]).iter().flatten());
            args.push(sha);
            go(&args)?;
            done(format!("Copied {} onto {on}", &sha[..7]))
        }
        Act::Stash { message, untracked } => {
            let mut args = vec!["stash", "push"];
            args.extend(untracked.then_some("--include-untracked"));
            let message = message.trim();
            if !message.is_empty() {
                args.extend(["-m", message]);
            }
            go(&args)?;
            done("Stashed the changes".into())
        }
        Act::Apply { sha, drop } => {
            stash_place(git, sha)?;
            // On a conflict git fails here, so the stash stays.
            go(&["stash", "apply", sha])?;
            if *drop {
                go(&["stash", "drop", &stash_place(git, sha)?])?;
            }
            done(if *drop { "Applied and dropped the stash" } else { "Applied the stash" }.into())
        }
        Act::DropStash(sha) => {
            go(&["stash", "drop", &stash_place(git, sha)?])?;
            done("Dropped the stash".into())
        }
        Act::Stage(paths) => {
            let args = [&["--literal-pathspecs", "add", "--all"], FROM_STDIN.as_slice()].concat();
            git.write(&args, Some(&paths_file(paths)), &never)?;
            done(String::new())
        }
        Act::Unstage(paths) => {
            // Before the first commit there is nothing to reset to.
            let first: &[&str] = if s.head.is_some() {
                &["--literal-pathspecs", "reset", "--quiet"]
            } else {
                &["--literal-pathspecs", "rm", "--cached", "--quiet", "-r"]
            };
            git.write(&[first, &FROM_STDIN].concat(), Some(&paths_file(paths)), &never)?;
            done(String::new())
        }
        Act::Hunk { patch, undo } => {
            let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
            args.extend(undo.then_some("--reverse"));
            args.push("-");
            git.write(&args, Some(patch), &never)?;
            done(String::new())
        }
        Act::Commit(message) => {
            go(&["commit", "-m", message.trim()])?;
            done(format!("Committed to {on}"))
        }
        Act::Continue(p) => {
            go(&[verb(p), "--continue"])?;
            done(format!("{} finished", name(p)))
        }
        Act::Abort(p) => {
            go(&[verb(p), "--abort"])?;
            done(format!("{} stopped", name(p)))
        }
    }
}

fn verb(p: &Pending) -> &'static str {
    match p {
        Pending::Merge => "merge",
        Pending::CherryPick => "cherry-pick",
        Pending::Revert => "revert",
        Pending::Rebase { .. } => "rebase",
    }
}

pub fn name(p: &Pending) -> &'static str {
    match p {
        Pending::Merge => "Merge",
        Pending::CherryPick => "Cherry-pick",
        Pending::Revert => "Revert",
        Pending::Rebase { .. } => "Rebase",
    }
}

/// The folder of the worktree that has `branch` checked out, when it is another one.
pub fn elsewhere(s: &State, branch: &str) -> Option<PathBuf> {
    s.locals.iter().find(|b| b.name == branch)?.worktree.clone()
}
