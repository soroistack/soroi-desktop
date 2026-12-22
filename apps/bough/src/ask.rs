//! The dialogs. Everything that can lose work or change a branch goes through one, which says what will happen.

use std::path::PathBuf;

use eframe::egui::Key;

use crate::actions::{self, Act};
use crate::app::{App, LabelKind};
use crate::format::count;
use crate::repo::{Kind, Pending, State};
use crate::theme::parts::Btn;

/// What a dialog button does.
#[derive(Clone, Debug)]
pub enum Then {
    Act(Act),
    Open(PathBuf),
    NewBranch(String),
    Stash,
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub label: String,
    pub kind: Btn,
    pub key: Key,
    pub then: Then,
}

impl Choice {
    fn enter(label: &str, then: Then) -> Choice {
        Choice { label: label.into(), kind: Btn::Primary, key: Key::Enter, then }
    }

    /// Enter never picks this one, so a quick key press cannot lose work.
    fn danger(label: &str, key: Key, then: Then) -> Choice {
        Choice { label: label.into(), kind: Btn::Danger, key, then }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    Checkout,
    Merge,
    Rebase,
}

#[derive(Clone, Debug)]
pub enum Modal {
    Confirm { title: String, text: String, choices: Vec<Choice> },
    Error { title: String, text: String },
    NewBranch { name: String, at: String, at_label: String, switch: bool },
    Stash { message: String, untracked: bool },
    Pick { what: PickFor, query: String, at: usize },
    Open { path: String },
    Keys,
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

impl App {
    fn state(&self) -> Option<&State> {
        self.repo.as_ref().map(|r| &r.state)
    }

    fn confirm(&mut self, title: String, text: String, choices: Vec<Choice>) {
        self.modal = Some(Modal::Confirm { title, text, choices });
    }

    pub fn choose(&mut self, then: Then) {
        self.modal = None;
        match then {
            Then::Act(a) => self.run(a),
            Then::Open(p) => self.open_repo(&p),
            Then::NewBranch(at) => self.ask_branch(&at),
            Then::Stash => self.ask_stash(),
        }
    }

    /// A branch name as git takes it. A tag with the same name would win, so then it is the full ref.
    fn rev(&self, branch: &str) -> String {
        let s = self.state();
        if !s.is_some_and(|s| s.tags.iter().any(|t| t.name == branch)) {
            branch.into()
        } else if s.is_some_and(|s| s.locals.iter().any(|b| b.name == branch)) {
            format!("refs/heads/{branch}")
        } else {
            format!("refs/remotes/{branch}")
        }
    }

    /// Names for the checkout, merge and rebase lists: local branches, then remote ones.
    pub fn branch_choices(&self, what: PickFor) -> Vec<String> {
        let Some(s) = self.state() else { return Vec::new() };
        let locals = s.locals.iter().filter(|b| Some(&b.name) != s.branch.as_ref()).map(|b| &b.name);
        let has_local = |r: &str| {
            let name = actions::split_remote(r, &s.remote_names).map_or(r, |x| x.1);
            s.locals.iter().any(|b| b.name == name)
        };
        let remotes = s.remotes.iter().map(|b| &b.name).filter(|r| what != PickFor::Checkout || !has_local(r));
        locals.chain(remotes).cloned().collect()
    }

    /// Opens the branch list with the selected commit's branch on top of the choices.
    pub fn ask_pick(&mut self, what: PickFor) {
        if what != PickFor::Checkout && self.state().is_none_or(|s| s.branch.is_none()) {
            return self.toast(false, "No branch is checked out", "Check one out first");
        }
        let list = self.branch_choices(what);
        if list.is_empty() {
            return self.toast(false, "There is no other branch", "");
        }
        let here = self.selected_commit().and_then(|c| self.repo.as_ref()?.labels.get(&c.sha));
        let at = here.and_then(|l| l.iter().find_map(|l| list.iter().position(|n| *n == l.name)));
        self.modal = Some(Modal::Pick { what, query: String::new(), at: at.unwrap_or(0) });
    }

    pub fn picked(&mut self, what: PickFor, name: &str) {
        self.modal = None;
        match what {
            PickFor::Checkout => self.ask_checkout(name),
            PickFor::Merge => self.ask_merge(name),
            PickFor::Rebase => self.ask_rebase(&self.rev(name), name),
        }
    }

    /// Checks out a local or remote branch.
    pub fn ask_checkout(&mut self, name: &str) {
        let Some(s) = self.state() else { return };
        if s.branch.as_deref() == Some(name) {
            return self.toast(true, &format!("Already on {name}"), "");
        }
        let act = if s.locals.iter().any(|b| b.name == name) {
            Act::Switch(name.into())
        } else {
            // The local branch of the same name is what the person means, when there is one.
            match actions::split_remote(name, &s.remote_names) {
                Some((_, own)) if s.locals.iter().any(|b| b.name == own) => Act::Switch(own.into()),
                _ => Act::Track(name.into()),
            }
        };
        if let Act::Switch(own) = &act
            && let Some(dir) = actions::elsewhere(s, own)
        {
            let text = format!("Git checks a branch out in one folder at a time. This one is in {}.", dir.display());
            let title = format!("{own} is open in another worktree");
            return self.confirm(title, text, vec![Choice::enter("Open that folder", Then::Open(dir))]);
        }
        self.leave(act);
    }

    pub fn ask_detach(&mut self, sha: &str) {
        let title = format!("Check out commit {}?", short(sha));
        let text = "You will be on no branch. It is fine for a look around. To keep commits you make there, start a new branch.";
        let look = Choice::enter("Check out", Then::Act(Act::Detach(sha.into())));
        let branch = Choice {
            label: "New branch here".into(),
            kind: Btn::Secondary,
            key: Key::B,
            then: Then::NewBranch(sha.into()),
        };
        if self.unnamed() > 0 {
            return self.leave(Act::Detach(sha.into()));
        }
        self.confirm(title, text.into(), vec![look, branch]);
    }

    fn unnamed(&self) -> usize {
        self.repo.as_ref().map_or(0, |r| actions::unnamed(&r.git, &r.state))
    }

    /// Runs a checkout. Asks first when it leaves commits that no branch holds.
    fn leave(&mut self, act: Act) {
        let n = self.unnamed();
        let Some(head) = self.state().and_then(|s| s.head.clone()).filter(|_| n > 0) else { return self.run(act) };
        let text = format!(
            "You are on no branch, and {} here {} in no other place. After the checkout only the hash {} leads back.",
            count(n, "commit"),
            if n == 1 { "is" } else { "are" },
            short(&head)
        );
        self.confirm(
            "Leave commits without a branch?".into(),
            text,
            vec![
                Choice::enter("Make a branch first", Then::NewBranch(head)),
                Choice::danger("Leave them", Key::L, Then::Act(act)),
            ],
        );
    }

    /// `at` is a commit. The branch that is there names it.
    pub fn ask_branch(&mut self, at: &str) {
        let Some(r) = &self.repo else { return };
        let labels = r.labels.get(at).into_iter().flatten();
        let named = labels.filter(|l| l.kind != LabelKind::Stash).map(|l| l.name.clone()).next();
        let at_label = named.unwrap_or_else(|| short(at).to_string());
        self.modal = Some(Modal::NewBranch { name: String::new(), at: at.into(), at_label, switch: true });
    }

    pub fn ask_stash(&mut self) {
        if self.state().is_none_or(|s| s.changes.is_empty()) {
            return self.toast(false, "Nothing to stash", "There are no uncommitted changes");
        }
        let untracked = self.state().is_some_and(|s| s.changes.iter().any(|c| c.unstaged == Some(Kind::Untracked)));
        self.modal = Some(Modal::Stash { message: String::new(), untracked });
    }

    pub fn ask_merge(&mut self, name: &str) {
        let rev = self.rev(name);
        let Some(r) = &self.repo else { return };
        let Some(on) = r.state.branch.clone() else {
            return self.toast(false, "No branch is checked out", "Check one out first");
        };
        let (new, own) = match actions::apart(&r.git, "HEAD", &rev) {
            Ok(n) => n,
            Err(e) => return self.toast(false, "Cannot compare the branches", &e),
        };
        if new == 0 {
            return self.toast(true, &format!("{on} already has everything from {name}"), "");
        }
        let n = count(new, "commit");
        let text = if own == 0 {
            format!("{on} has no commits of its own, so it moves forward {n} to {name}. {name} does not change.")
        } else {
            format!("{on} gets {n} from {name} and a merge commit that joins them. {name} does not change.")
        };
        let title = format!("Merge {name} into {on}?");
        self.confirm(title, text, vec![Choice::enter("Merge", Then::Act(Act::Merge(rev)))]);
    }

    /// `rev` is what git gets, `name` what the person reads.
    pub fn ask_rebase(&mut self, rev: &str, name: &str) {
        let Some(r) = &self.repo else { return };
        let Some(on) = r.state.branch.clone() else {
            return self.toast(false, "No branch is checked out", "Check one out first");
        };
        let sizes = actions::apart(&r.git, "HEAD", rev).and_then(|a| Ok((a, actions::rewritten(&r.git, rev)?)));
        let ((new, own), (all, pushed)) = match sizes {
            Ok(n) => n,
            Err(e) => return self.toast(false, "Cannot compare the branches", &e),
        };
        if new == 0 {
            return self.toast(true, &format!("{on} already sits on {name}"), "");
        }
        let title = format!("Rebase {on} onto {name}?");
        let then = Then::Act(Act::Rebase(rev.into()));
        if own == 0 {
            let text = format!("{on} has no commits of its own, so it moves forward {}.", count(new, "commit"));
            return self.confirm(title, text, vec![Choice::enter("Rebase", then)]);
        }
        let mut text = format!("Git writes {} of {on} again on top of {name}, with new hashes.", count(all, "commit"));
        if own > all {
            text.push_str(" The merge commits between them go away.");
        }
        if pushed == 0 {
            return self.confirm(title, text, vec![Choice::enter("Rebase", then)]);
        }
        text.push_str(&format!(
            "\n\n{} already on a remote. The next push must replace {}, and everyone else on {on} has to reset their copy.",
            if pushed == 1 { "1 of them is".into() } else { format!("{pushed} of them are") },
            if pushed == 1 { "it" } else { "them" },
        ));
        self.confirm(title, text, vec![Choice::danger("Rebase", Key::R, then)]);
    }

    pub fn ask_cherry_pick(&mut self, sha: &str) {
        let Some(r) = &self.repo else { return };
        let (Some(c), Some(on)) = (r.commit(sha), r.state.branch.clone()) else {
            return self.toast(false, "No branch is checked out", "Check one out first");
        };
        let merge = c.parents.len() > 1;
        let mut text = format!("\u{201c}{}\u{201d} is copied onto {on} as a new commit.", c.subject);
        if merge {
            text.push_str(" It is a merge, so the copy has everything the merge brought in.");
        }
        let act = Act::CherryPick { sha: sha.into(), merge };
        self.confirm(format!("Cherry-pick {}?", short(sha)), text, vec![Choice::enter("Cherry-pick", Then::Act(act))]);
    }

    pub fn ask_drop(&mut self, sha: &str) {
        let Some(x) = self.state().and_then(|s| s.stashes.iter().find(|x| x.sha == sha)) else { return };
        let text = format!("\u{201c}{}\u{201d} goes away with every change in it. There is no undo.", x.message);
        let drop = Choice::danger("Drop it", Key::D, Then::Act(Act::DropStash(sha.into())));
        self.confirm("Drop this stash?".into(), text, vec![drop]);
    }

    pub fn pull(&mut self) {
        match self.state().map(|s| s.current().map(|b| (b.name.clone(), b.upstream.clone(), b.gone))) {
            Some(Some((_, up, false))) if !up.is_empty() => self.run(Act::Pull),
            Some(Some((name, up, true))) => {
                self.toast(false, &format!("{up} is gone"), &format!("Someone deleted it. {name} is only here now"));
            }
            Some(Some((name, ..))) => {
                self.toast(false, &format!("{name} follows no remote branch"), "Push it first");
            }
            _ => self.toast(false, "No branch is checked out", "Check one out first"),
        }
    }

    pub fn ask_diverged(&mut self) {
        let Some(b) = self.state().and_then(|s| s.current()).cloned() else { return };
        let text = format!(
            "{} has {} that {} does not have, and {} the other way around.\n\nMerge joins them with a merge commit. Rebase writes your {} again on top of the new ones.",
            b.name,
            count(b.ahead, "commit"),
            b.upstream,
            count(b.behind, "commit"),
            if b.ahead == 1 { "commit" } else { "commits" },
        );
        self.confirm(
            format!("{} and {} both moved on", b.name, b.upstream),
            text,
            vec![
                Choice::enter("Merge", Then::Act(Act::Merge("@{upstream}".into()))),
                Choice {
                    label: "Rebase".into(),
                    kind: Btn::Secondary,
                    key: Key::R,
                    then: Then::Act(Act::Rebase("@{upstream}".into())),
                },
            ],
        );
    }

    pub fn push(&mut self) {
        let Some(s) = self.state() else { return };
        let Some(b) = s.current().cloned() else {
            return self.toast(false, "No branch is checked out", "Check one out first");
        };
        if s.remote_names.is_empty() {
            return self.toast(false, "There is no remote", "Add one with git remote add");
        }
        let push = |remote: &str, follow, lease| {
            Then::Act(Act::Push { branch: b.name.clone(), remote: remote.into(), follow, lease })
        };
        if !actions::own_upstream(&b) {
            let known = |n: &str| s.remote_names.iter().find(|r| *r == n);
            let remote = known(&b.remote).or(known("origin")).or(s.remote_names.first()).cloned().unwrap_or_default();
            let mut text = format!("{} goes to {remote} as {remote}/{}, and follows it from now on.", b.name, b.name);
            if !b.upstream.is_empty() && !b.gone {
                text.push_str(&format!(" Until now it followed {}, which does not change.", b.upstream));
            }
            let title = format!("Push {} to {remote}?", b.name);
            let then = push(&remote, true, None);
            return self.confirm(title, text, vec![Choice::enter("Push", then)]);
        }
        let up = &b.upstream;
        match (b.ahead, b.behind) {
            (0, 0) => self.toast(true, &format!("{up} has everything"), ""),
            (0, n) => self.toast(false, "Nothing to push", &format!("{up} has {} to pull", count(n, "new commit"))),
            (_, 0) => self.choose(push(&b.remote, false, None)),
            (_, n) => {
                let tip = s.remotes.iter().find(|r| r.name == *up).map(|r| r.sha.clone());
                let range = format!("HEAD..{}", tip.as_deref().unwrap_or("HEAD"));
                let lost = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.git.read_text(&["log", "--format=\u{2022} %s, %an", "-n", "4", &range, "--"]).ok());
                let mut text = format!("{up} has {} that {} does not have:\n", count(n, "commit"), b.name);
                text.push_str(&lost.unwrap_or_default());
                if n > 4 {
                    text.push_str(&format!("\nand {} more", n - 4));
                }
                text.push_str(&format!(
                    "\n\nPull brings them here first. Replace deletes them from {up} for everyone. After a rebase of your own branch that is what you want."
                ));
                self.confirm(
                    format!("{up} moved on"),
                    text,
                    vec![
                        Choice::enter("Pull", Then::Act(Act::Pull)),
                        Choice::danger(&format!("Replace {up}"), Key::R, push(&b.remote, false, tip)),
                    ],
                );
            }
        }
    }

    /// The remote branch got commits after the last fetch, so git refused the push.
    pub fn ask_behind(&mut self) {
        let Some(up) = self.state().and_then(|s| s.current()).map(|b| b.upstream.clone()) else { return };
        let text = "Someone pushed after your last fetch, so nothing was sent. Pull brings their commits here. Then push again.";
        self.confirm(format!("{up} has newer commits"), text.into(), vec![Choice::enter("Pull", Then::Act(Act::Pull))]);
    }

    /// Git refuses to touch files with uncommitted changes. It names them on indented lines.
    pub fn ask_in_the_way(&mut self, doing: &str, error: &str) {
        let files: Vec<&str> = error.lines().filter(|l| l.starts_with(['\t', ' '])).map(str::trim).take(5).collect();
        let list = if files.is_empty() { String::new() } else { format!("\n\n{}", files.join("\n")) };
        let text =
            format!("{doing} would write over them, so nothing changed. Stash or commit them, then try again.{list}");
        self.confirm("Uncommitted changes are in the way".into(), text, vec![Choice::enter("Stash them", Then::Stash)]);
    }

    /// Stages files, but asks when one still has conflict markers.
    pub fn stage(&mut self, paths: Vec<String>) {
        let Some(r) = &self.repo else { return };
        let in_conflict =
            |p: &&String| r.state.changes.iter().any(|c| c.path == **p && c.unstaged == Some(Kind::Conflict));
        let check: Vec<String> = paths.iter().filter(in_conflict).cloned().collect();
        let marked = actions::with_markers(&r.git, &check);
        let Some(first) = marked.first() else { return self.run(Act::Stage(paths)) };
        let text = format!("{first} still has <<<<<<< and >>>>>>> lines. Staging it says the conflict is solved.");
        let stage = Choice::danger("Stage anyway", Key::S, Then::Act(Act::Stage(paths)));
        self.confirm("Conflict markers are still there".into(), text, vec![stage]);
    }

    pub fn ask_abort(&mut self, p: &Pending) {
        let name = actions::name(p);
        let on = match p {
            Pending::Rebase { branch, .. } if !branch.is_empty() => branch.clone(),
            _ => self.state().and_then(|s| s.branch.clone()).unwrap_or("the branch".into()),
        };
        let text = format!(
            "{on} goes back to where it was before. What you changed in files since then, like solved conflicts, is lost."
        );
        let back = Choice::danger("Go back", Key::G, Then::Act(Act::Abort(p.clone())));
        self.confirm(format!("Stop the {}?", name.to_lowercase()), text, vec![back]);
    }
}
