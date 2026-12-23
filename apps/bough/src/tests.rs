//! The git side against real repositories, each made in its own temp folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use crate::actions::{self, Act, Outcome};
use crate::demo;
use crate::diff::LineKind;
use crate::git::{self, Git};
use crate::graph::Graph;
use crate::repo::{self, Kind, Pending, State};

struct Sandbox {
    dir: PathBuf,
    git: Git,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!("bough-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

impl Sandbox {
    fn demo() -> Sandbox {
        let dir = temp();
        let git = git::open(&demo::make(&dir).unwrap()).unwrap();
        Sandbox { dir, git }
    }

    fn empty() -> Sandbox {
        let dir = temp();
        demo::init(&dir.join("repo")).unwrap();
        let git = git::open(&dir.join("repo")).unwrap();
        Sandbox { dir, git }
    }

    fn put(&self, path: &str, text: &str) {
        let p = self.git.root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn text(&self, path: &str) -> String {
        std::fs::read_to_string(self.git.root.join(path)).unwrap()
    }

    fn sh(&self, args: &[&str]) -> String {
        demo::git(&self.git.root, args, b"").unwrap()
    }

    fn commit(&self, path: &str, text: &str, message: &str) {
        self.put(path, text);
        self.sh(&["add", "-A"]);
        self.sh(&["commit", "-q", "-m", message]);
    }

    fn state(&self) -> State {
        repo::state(&self.git).unwrap()
    }

    fn act(&self, act: Act) -> Result<Outcome, String> {
        actions::run(&self.git, &self.state(), &act, &AtomicBool::new(false))
    }

    fn history(&self, s: &State) -> Vec<repo::Commit> {
        let (tx, rx) = mpsc::channel();
        let _more = repo::history(&self.git, s, 0, move |p| tx.send(p).unwrap());
        let page = rx.recv().unwrap().unwrap();
        assert!(page.done);
        page.commits
    }
}

fn lines(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn the_demo_reads_whole() {
    let b = Sandbox::demo();
    let s = b.state();
    let main = s.current().unwrap();
    assert_eq!((main.name.as_str(), main.ahead, main.behind), ("main", 2, 0));
    assert_eq!(s.locals.iter().find(|x| x.name == "loyalty-stamps").unwrap().behind, 1);
    assert_eq!(
        s.remotes.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        ["origin/loyalty-stamps", "origin/main", "origin/table-codes"]
    );
    assert_eq!((s.tags.len(), s.stashes.len(), s.changes.len()), (3, 1, 3));

    let log = b.history(&s);
    // The index commit of the stash stays out, and the stash hangs on one parent.
    assert_eq!(log.iter().filter(|c| c.sha == s.stashes[0].sha && c.parents.len() == 1).count(), 1);
    assert!(!log.iter().any(|c| c.subject.starts_with("index on")));
    let mut g = Graph::new(s.head.as_deref(), true);
    for c in &log {
        g.push(&c.sha, &c.parents);
    }
    assert_eq!(g.rows.len(), log.len() + 1);
    let head = log.iter().position(|c| Some(&c.sha) == s.head.as_ref()).unwrap();
    assert_eq!(g.rows[head + 1].lane, 0);

    let merge = log.iter().find(|c| c.subject.contains("'card-payments'")).unwrap();
    let d = repo::details(&b.git, &merge.sha, merge.parents.first().map(String::as_str), None).unwrap();
    let names: Vec<&str> = d.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, ["src/payments.ts", "test/payments.test.ts"]);
    assert_eq!(d.files[0].lines, Some((7, 0)));
    let first = log.last().unwrap();
    assert_eq!(repo::details(&b.git, &first.sha, None, None).unwrap().files.len(), 3);
}

#[test]
fn renames_binary_files_and_odd_names_have_patches() {
    let b = Sandbox::empty();
    b.commit("a dir/vana nimi õ.txt", &lines(20), "one");
    std::fs::write(b.git.root.join("pic.bin"), [0, 1, 2, 0]).unwrap();
    b.sh(&["mv", "a dir/vana nimi õ.txt", "[uus].txt"]);
    b.put("[uus].txt", &(lines(20) + "more\n"));
    b.sh(&["add", "-A"]);
    b.sh(&["commit", "-qm", "two"]);
    let c = &b.history(&b.state())[0];
    let d = repo::details(&b.git, &c.sha, Some(&c.parents[0]), None).unwrap();
    let moved = d.files.iter().find(|f| f.path == "[uus].txt").unwrap();
    assert_eq!((moved.kind, moved.orig.as_deref()), (Kind::Renamed, Some("a dir/vana nimi õ.txt")));
    assert_eq!(moved.lines, Some((1, 0)));
    let diff = repo::commit_diff(&b.git, moved).unwrap();
    assert_eq!(diff.lines.iter().filter(|l| l.kind == LineKind::Added).count(), 1);
    let pic = d.files.iter().find(|f| f.path == "pic.bin").unwrap();
    assert_eq!(pic.lines, None);
    assert!(repo::commit_diff(&b.git, pic).unwrap().note.unwrap().contains("binary"));
}

#[test]
fn a_hunk_lands_on_its_own_lines_in_a_file_of_look_alikes() {
    let b = Sandbox::empty();
    // Every block is the same, so only the line number tells git where the hunk goes.
    let block = "{\n  a\n  b\n  c\n  d\n  e\n  f\n  g\n}\n";
    b.commit("x", &block.repeat(12), "one");
    let mut want: Vec<String> = block.repeat(12).lines().map(|l| format!("{l}\n")).collect();
    let mut work = want.clone();
    // Nine new lines on top move the second hunk by exactly one block.
    work.insert(0, "new\n".repeat(9));
    let at = 9 * 6 + 5;
    work[at] = "  changed\n".into();
    b.put("x", &work.concat());

    let s = b.state();
    let d = repo::work_diff(&b.git, &s.changes[0], false).unwrap();
    assert_eq!(d.hunks.len(), 2);
    b.act(Act::Hunk { patch: d.patch(1, false), undo: false }).unwrap();
    want[at - 1] = "  changed\n".into();
    assert_eq!(b.sh(&["show", ":x"]), want.concat().trim());

    // With both staged, taking the second one out again leaves only the first.
    b.act(Act::Stage(vec!["x".into()])).unwrap();
    let s = b.state();
    let d = repo::work_diff(&b.git, &s.changes[0], true).unwrap();
    b.act(Act::Hunk { patch: d.patch(1, true), undo: true }).unwrap();
    assert_eq!(b.sh(&["show", ":x"]), ("new\n".repeat(9) + &block.repeat(12)).trim());
    assert_eq!(b.text("x"), work.concat(), "the file on disk never changes");
}

#[test]
fn stage_unstage_and_commit_from_the_first_commit_on() {
    let b = Sandbox::empty();
    b.put("a.txt", "a\n");
    b.put("*.txt", "star\n");
    assert_eq!(b.state().head, None);
    b.act(Act::Stage(vec!["*.txt".into()])).unwrap();
    let staged = |s: &State| -> Vec<String> {
        s.changes.iter().filter(|c| c.staged.is_some()).map(|c| c.path.clone()).collect()
    };
    // The star is a file name here, not a pattern.
    assert_eq!(staged(&b.state()), ["*.txt"]);
    b.act(Act::Unstage(vec!["*.txt".into()])).unwrap();
    assert!(staged(&b.state()).is_empty());
    assert_eq!(b.text("*.txt"), "star\n");
    b.act(Act::Stage(vec!["a.txt".into()])).unwrap();
    b.act(Act::Commit("- first\n\nwith a body".into())).unwrap();
    let s = b.state();
    let log = b.history(&s);
    assert_eq!(log[0].subject, "- first");
    std::fs::remove_file(b.git.root.join("a.txt")).unwrap();
    b.act(Act::Stage(vec!["a.txt".into()])).unwrap();
    assert_eq!(b.state().changes.iter().find(|c| c.path == "a.txt").unwrap().staged, Some(Kind::Deleted));
    b.act(Act::Unstage(vec!["a.txt".into()])).unwrap();
    assert_eq!(b.state().changes.iter().find(|c| c.path == "a.txt").unwrap().staged, None);
}

#[test]
fn a_conflict_can_be_finished_or_taken_back() {
    let b = Sandbox::empty();
    b.commit("a", "one\n", "one");
    b.act(Act::NewBranch { name: "side".into(), at: "HEAD".into(), switch: true }).unwrap();
    b.commit("a", "side\n", "side");
    b.act(Act::Switch("main".into())).unwrap();
    b.commit("a", "main\n", "main");
    let before = b.state().head;

    assert!(b.act(Act::Merge("side".into())).unwrap_err().contains("CONFLICT"));
    let s = b.state();
    assert_eq!((s.pending.clone(), s.changes[0].unstaged), (Some(Pending::Merge), Some(Kind::Conflict)));
    assert_eq!(actions::with_markers(&b.git, &["a".into()]), ["a"]);
    b.act(Act::Abort(Pending::Merge)).unwrap();
    assert_eq!((b.state().head, b.text("a").as_str()), (before, "main\n"));

    b.act(Act::Merge("side".into())).unwrap_err();
    b.put("a", "both\n");
    b.act(Act::Stage(vec!["a".into()])).unwrap();
    b.act(Act::Continue(Pending::Merge)).unwrap();
    let s = b.state();
    assert_eq!(s.pending, None);
    assert_eq!(b.history(&s)[0].subject, "Merge branch 'side'");

    b.act(Act::NewBranch { name: "late".into(), at: "HEAD~1".into(), switch: true }).unwrap();
    b.commit("a", "late\n", "late");
    assert_eq!(actions::rewritten(&b.git, "refs/heads/side").unwrap(), (2, 0));
    b.act(Act::Rebase("refs/heads/side".into())).unwrap_err();
    let p = b.state().pending.unwrap();
    assert!(matches!(&p, Pending::Rebase { branch, .. } if branch == "late"));
    b.act(Act::Abort(p)).unwrap();
    assert_eq!(b.state().branch.as_deref(), Some("late"));
}

#[test]
fn pull_moves_forward_and_asks_when_both_sides_moved() {
    let b = Sandbox::demo();
    b.act(Act::Stash { message: String::new(), untracked: true }).unwrap();
    b.act(Act::Switch("loyalty-stamps".into())).unwrap();
    assert_eq!(b.act(Act::Pull), Ok(Outcome::Done("Pulled 1 commit into loyalty-stamps".into())));
    b.act(Act::Switch("main".into())).unwrap();
    let head = b.state().head;
    assert_eq!(b.act(Act::Pull), Ok(Outcome::Diverged));
    assert_eq!(b.state().head, head, "nothing moves before the person picks");
    b.act(Act::Rebase("@{upstream}".into())).unwrap();
    let s = b.state();
    assert_eq!((s.current().unwrap().ahead, s.current().unwrap().behind), (2, 0));
    b.act(Act::Track("origin/table-codes".into())).unwrap();
    assert_eq!(b.state().current().unwrap().upstream, "origin/table-codes");
}

#[test]
fn push_goes_to_its_own_branch_and_the_lease_guards_a_replace() {
    let b = Sandbox::demo();
    b.act(Act::Stash { message: String::new(), untracked: true }).unwrap();
    let push =
        |lease: Option<String>| Act::Push { branch: "main".into(), remote: "origin".into(), follow: false, lease };
    // Someone pushed after the last fetch, so both a plain push and one with the old lease must fail.
    let known = b.state().remotes.iter().find(|r| r.name == "origin/main").unwrap().sha.clone();
    b.act(push(None)).unwrap_err();
    b.act(push(Some(known))).unwrap_err();
    b.act(Act::Fetch).unwrap();
    let known = b.state().remotes.iter().find(|r| r.name == "origin/main").unwrap().sha.clone();
    b.act(push(Some(known))).unwrap();
    assert_eq!(b.state().current().unwrap().ahead, 0);

    // A branch made from origin/main follows it, but it is not its own branch there.
    b.sh(&["switch", "-q", "-c", "fix", "--track", "origin/main"]);
    let s = b.state();
    assert_eq!(s.current().unwrap().upstream, "origin/main");
    assert!(!actions::own_upstream(s.current().unwrap()));
    b.commit("a", "a\n", "fix");
    b.act(Act::Push { branch: "fix".into(), remote: "origin".into(), follow: true, lease: None }).unwrap();
    let s = b.state();
    assert!(actions::own_upstream(s.current().unwrap()));
    assert_eq!(s.current().unwrap().upstream, "origin/fix");
}

#[test]
fn a_stash_keeps_untracked_files_and_drops_by_its_own_id() {
    let b = Sandbox::empty();
    b.commit("a", "one\n", "one");
    b.put("a", "two\n");
    b.put("new", "n\n");
    b.act(Act::Stash { message: "first".into(), untracked: true }).unwrap();
    assert!(b.state().changes.is_empty());
    let first = b.state().stashes[0].clone();
    let d = repo::details(&b.git, &first.sha, Some(&first.base), first.untracked.as_deref()).unwrap();
    assert_eq!(d.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a", "new"]);
    // A newer stash moves the first one down the list.
    b.put("a", "three\n");
    b.sh(&["stash", "push", "-q", "-m", "second"]);
    b.act(Act::Apply { sha: first.sha.clone(), drop: true }).unwrap();
    assert_eq!((b.text("a").as_str(), b.text("new").as_str()), ("two\n", "n\n"));
    let left = b.state().stashes;
    assert_eq!(left.len(), 1);
    assert!(left[0].message.contains("second"));
    assert!(b.act(Act::DropStash(first.sha)).is_err());
    // It does not fit on top of the changes, so it must stay.
    assert!(b.act(Act::Apply { sha: left[0].sha.clone(), drop: true }).is_err());
    assert_eq!(b.state().stashes.len(), 1);
}

#[test]
fn commits_without_a_branch_are_counted_before_leaving_them() {
    let b = Sandbox::empty();
    b.commit("a", "one\n", "one");
    b.act(Act::Detach(b.state().head.unwrap())).unwrap();
    assert_eq!(actions::unnamed(&b.git, &b.state()), 0);
    b.commit("a", "two\n", "two");
    assert_eq!(actions::unnamed(&b.git, &b.state()), 1);
}

#[test]
fn open_finds_the_top_folder_and_says_when_there_is_none() {
    let b = Sandbox::empty();
    b.commit("deep/er/a", "a", "one");
    assert_eq!(git::open(&b.git.root.join("deep/er")).unwrap(), b.git);
    let none = temp();
    std::fs::create_dir_all(&none).unwrap();
    let e = git::open(&none).unwrap_err();
    std::fs::remove_dir_all(&none).unwrap();
    assert!(e.contains("not in a git repository"), "{e}");
    assert!(git::open(Path::new("/nope/nope")).is_err());
}
