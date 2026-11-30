//! The checkout a folder belongs to, read from the .git files. It never runs git.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Checkout {
    pub top: PathBuf,
    /// The name of the main checkout's folder.
    pub repo: String,
    pub worktree: Option<String>,
    pub branch: String,
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn find(dir: &Path) -> Option<Checkout> {
    let top = dir.ancestors().find(|d| d.join(".git").exists())?;
    let dot = top.join(".git");
    if dot.is_dir() {
        return Some(Checkout { top: top.into(), repo: name(top), worktree: None, branch: branch(&dot) });
    }
    // A worktree or a submodule has a .git file with "gitdir: <path>".
    let text = std::fs::read_to_string(&dot).ok()?;
    let gitdir = top.join(text.trim().strip_prefix("gitdir:")?.trim());
    let branch = branch(&gitdir);
    let main = gitdir.parent().filter(|p| name(p) == "worktrees").and_then(Path::parent);
    Some(match main {
        Some(main_git) => {
            let repo = main_git.parent().filter(|_| name(main_git) == ".git").map_or_else(|| name(main_git), name);
            Checkout { top: top.into(), repo, worktree: Some(name(top)), branch }
        }
        None => Checkout { top: top.into(), repo: name(top), worktree: None, branch },
    })
}

/// The branch name, or the short commit of a detached HEAD.
fn branch(gitdir: &Path) -> String {
    let head = std::fs::read_to_string(gitdir.join("HEAD")).unwrap_or_default();
    match head.trim().strip_prefix("ref: refs/heads/") {
        Some(b) => b.to_string(),
        None => format!("detached at {}", head.trim().chars().take(8).collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn main_checkout_and_worktree() {
        let d = std::env::temp_dir().join(format!("moorings-git-{}", std::process::id()));
        let wt = d.join("shop/.claude/worktrees/fix-cart");
        fs::create_dir_all(d.join("shop/.git/worktrees/fix-cart")).unwrap();
        fs::create_dir_all(wt.join("apps/web")).unwrap();
        fs::write(d.join("shop/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(d.join("shop/.git/worktrees/fix-cart/HEAD"), "ref: refs/heads/fix/cart\n").unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", d.join("shop/.git/worktrees/fix-cart").display())).unwrap();
        let c = find(&wt.join("apps/web")).unwrap();
        assert_eq!((c.repo.as_str(), c.worktree.as_deref(), c.branch.as_str()), ("shop", Some("fix-cart"), "fix/cart"));
        assert_eq!(c.top, wt);
        let m = find(&d.join("shop")).unwrap();
        assert_eq!((m.worktree, m.branch.as_str()), (None, "main"));
        fs::remove_dir_all(&d).unwrap();
    }
}
