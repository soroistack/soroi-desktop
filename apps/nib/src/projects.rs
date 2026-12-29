//! Goes from one repository to another in the same window.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::buffer::{Buffer, Role};
use crate::editor::{Editor, Mode};
use crate::picker::Item;
use crate::settings::tilde;
use crate::window::{Node, Tab};

pub struct Project {
    pub root: PathBuf,
    pub branch: String,
    /// When git last wrote to it.
    pub time: i64,
}

fn seconds(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The git folder of a repository or of a worktree.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let link = std::fs::read_to_string(dot).ok()?;
    let dir = root.join(link.strip_prefix("gitdir:")?.trim());
    dir.is_dir().then_some(dir)
}

fn project(root: PathBuf) -> Option<Project> {
    let dir = git_dir(&root)?;
    let head = std::fs::read_to_string(dir.join("HEAD")).ok()?;
    let branch =
        head.trim().strip_prefix("ref: refs/heads/").map_or_else(|| head[..8.min(head.len())].into(), String::from);
    let time = ["index", "HEAD"].iter().filter_map(|f| dir.join(f).metadata().ok()?.modified().ok()).max();
    Some(Project { root, branch, time: seconds(time?) })
}

/// The repositories around the ones that were used, and their worktrees. The newest come first.
pub fn find(used: &[PathBuf]) -> Vec<Project> {
    let is_root = |p: &&Path| p.join(".git").exists();
    let mut roots: BTreeSet<PathBuf> =
        used.iter().filter_map(|p| p.ancestors().find(is_root)).map(Path::to_path_buf).collect();
    // A worktree in the folder of its repository says nothing about where projects are.
    let homes: BTreeSet<PathBuf> = roots
        .iter()
        .filter(|r| r.join(".git").is_dir())
        .filter_map(|r| r.parent())
        .map(Path::to_path_buf)
        .chain(dirs::home_dir().map(|h| h.join("Code")))
        .collect();
    for h in homes {
        let near = std::fs::read_dir(h).into_iter().flatten().flatten().map(|e| e.path());
        roots.extend(near.filter(|p| p.join(".git").exists()));
    }
    let trees: Vec<PathBuf> = roots
        .iter()
        .flat_map(|r| std::fs::read_dir(r.join(".git/worktrees")).into_iter().flatten().flatten())
        .filter_map(|e| std::fs::read_to_string(e.path().join("gitdir")).ok())
        .filter_map(|s| Some(Path::new(s.trim()).parent()?.to_path_buf()))
        .collect();
    roots.extend(trees);
    let mut out: Vec<Project> = roots.into_iter().filter_map(project).collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.time));
    out
}

impl Editor {
    pub fn pick_project(&mut self) {
        let used: Vec<PathBuf> = self.recent.iter().take(100).cloned().chain([self.cwd.clone()]).collect();
        let all = find(&used);
        let row = |p: &Project| Item {
            text: tilde(&p.root).replace("/.claude/worktrees/", " › "),
            note: format!("{}   {}", p.branch, crate::git::ago(p.time)),
            ..Item::default()
        };
        let rows = all.iter().map(row).collect();
        self.choose("Open a project", rows, move |ed, i| ed.go_project(all[i].root.clone()));
    }

    /// Goes to the home folder, which stands for no project, and shows the list to choose the next one.
    pub fn close_project(&mut self) {
        self.go_project(dirs::home_dir().unwrap_or_else(|| "/".into()));
    }

    pub fn has_project(&self) -> bool {
        dirs::home_dir().is_none_or(|h| self.cwd != h)
    }

    pub fn go_project(&mut self, root: PathBuf) {
        match self.busy_terminal() {
            Some(name) => self.ask(
                format!("{name} still runs in a terminal"),
                &[('s', "Stop it and go on"), ('n', "Stay here")],
                move |ed, c| {
                    if c == 's' {
                        ed.open_project(root);
                    }
                },
            ),
            None => self.open_project(root),
        }
    }

    /// Leaves this folder as the end of Nib would and starts in another one.
    pub fn open_project(&mut self, root: PathBuf) {
        self.leave();
        self.stop_preview();
        self.lsp_stop();
        self.terms.clear();
        self.wins.clear();
        self.bufs.clear();
        self.tabs.clear();
        self.tree = Default::default();
        self.why = Default::default();
        (self.repo, self.blame, self.blame_asked, self.insert, self.capture) = (None, None, None, None, None);
        (self.picker, self.last_picker, self.cmdline, self.completion, self.snippet) = (None, None, None, None, None);
        (self.float, self.message, self.term_copy, self.flash) = (None, None, None, None);
        self.pending.clear();
        self.list.clear();
        self.graph.clear();
        self.mode = Mode::Normal;
        let buf = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
        let win = self.add_window(buf);
        self.tabs.push(Tab::new(Node::Leaf(win), win));
        (self.tab, self.last_tab, self.keep) = (0, 0, true);
        self.cwd = root;
        let _ = std::env::set_current_dir(&self.cwd);
        self.layout();
        self.load_session();
        self.take_rescued();
        self.refresh_repo();
        self.scroll_to_cursor();
        if !self.has_project() {
            self.pick_project();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_repositories_next_to_the_used_ones_and_their_worktrees() {
        let dir = std::env::temp_dir().join(format!("nib-projects-{}", std::process::id()));
        let git = |at: &Path, args: &[&str]| {
            std::fs::create_dir_all(at).unwrap();
            crate::git::run(at, args).unwrap();
        };
        let (a, b, tree) = (dir.join("a"), dir.join("b"), dir.join("a/trees/fix"));
        git(&a, &["init", "-q", "-b", "main"]);
        git(&b, &["init", "-q", "-b", "main"]);
        git(&a, &["-c", "user.name=a", "-c", "user.email=a@b.test", "commit", "-q", "--allow-empty", "-m", "x"]);
        git(&a, &["worktree", "add", "-q", "-b", "fix", tree.to_str().unwrap()]);
        let all = find(&[a.join("src/main.rs")]);
        let named = |p: &Path| all.iter().find(|x| x.root == p).map(|x| x.branch.as_str());
        assert_eq!((named(&a), named(&b), named(&tree)), (Some("main"), Some("main"), Some("fix")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
