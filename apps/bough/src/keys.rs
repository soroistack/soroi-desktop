use eframe::egui::{self, Event, Id, Key as K, Modifiers};

use crate::app::{App, FileKey, Focus, Sel};
use crate::ask::{Modal, PickFor};
use crate::repo::Kind;

pub const SEARCH_ID: &str = "bough-search";
pub const MESSAGE_ID: &str = "bough-message";

pub const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Move",
        &[
            ("\u{2191} \u{2193}  J K", "Next or previous commit, or file"),
            ("PgUp  PgDn", "One page"),
            ("Home  End", "First, last"),
            ("Enter  \u{2192}", "Into the files of the commit"),
            ("Esc  \u{2190}", "Back to the graph"),
            ("G", "The checked-out commit"),
            ("W", "Uncommitted changes"),
            ("/  Ctrl F", "Search"),
            ("Ctrl O", "Open another repository"),
        ],
    ),
    (
        "Uncommitted changes",
        &[
            ("Space", "Stage or unstage the file"),
            ("H", "Stage or unstage the hunk"),
            ("N  Shift N", "Next, previous hunk"),
            ("A  Shift A", "Stage all, unstage all"),
            ("C", "Write the message"),
            ("Ctrl Enter", "Commit"),
        ],
    ),
    (
        "Branches",
        &[
            ("O", "Check out a branch"),
            ("B", "New branch at the selected commit"),
            ("M", "Merge a branch into this one"),
            ("R", "Rebase this branch"),
            ("Y", "Cherry-pick the selected commit"),
            ("S", "Stash the changes"),
        ],
    ),
    (
        "Remote",
        &[
            ("F", "Fetch"),
            ("P", "Pull"),
            ("Shift P", "Push"),
            ("Ctrl C", "Copy the commit hash"),
            ("?  F1", "These keys"),
        ],
    ),
];

impl App {
    pub fn keys(&mut self, ctx: &egui::Context) {
        // An open dialog or menu takes its keys itself.
        if self.bug.is_open() || self.modal.is_some() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let plain = |k: K| press(k, Modifiers::NONE);
        if press(K::O, Modifiers::COMMAND) {
            self.modal = Some(Modal::Open { path: String::new() });
            return;
        }
        if self.theme_menu && plain(K::Escape) {
            self.theme_menu = false;
        }
        if self.repo.is_none() {
            return;
        }
        if press(K::Enter, Modifiers::COMMAND) {
            return self.commit();
        }
        if press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        let blur = |id: &str| ctx.memory_mut(|m| m.surrender_focus(Id::unique(id)));
        let focused = ctx.memory(|m| m.focused());
        if focused == Some(Id::unique(SEARCH_ID)) {
            if press(K::Enter, Modifiers::SHIFT) || plain(K::ArrowUp) {
                self.next_hit(false);
            } else if plain(K::Enter) || plain(K::ArrowDown) {
                self.next_hit(true);
            } else if plain(K::Escape) {
                self.clear_search();
                blur(SEARCH_ID);
            }
            return;
        }
        if focused.is_some() {
            if focused == Some(Id::unique(MESSAGE_ID)) && plain(K::Escape) {
                blur(MESSAGE_ID);
            }
            return;
        }
        if plain(K::F1) || plain(K::Questionmark) {
            self.modal = Some(Modal::Keys);
            return;
        }
        if plain(K::Slash) {
            self.focus_search = true;
            return;
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)))
            && let Some(c) = self.selected_commit()
        {
            ctx.copy_text(c.sha.clone());
            let short = c.sha[..7].to_string();
            self.toast(true, &format!("Copied {short}"), "");
        }
        match self.focus {
            Focus::Graph => self.graph_keys(&plain),
            Focus::Files => self.file_keys(&press),
        }
        self.action_keys(&press);
    }

    fn graph_keys(&mut self, plain: &impl Fn(K) -> bool) {
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::J, 1),
            (K::ArrowUp, -1),
            (K::K, -1),
            (K::PageDown, 20),
            (K::PageUp, -20),
            (K::Home, isize::MIN),
            (K::End, isize::MAX),
        ] {
            if plain(k) {
                self.move_row(step);
            }
        }
        if plain(K::Enter) || plain(K::ArrowRight) || plain(K::L) {
            self.move_file(0);
        }
        if plain(K::Escape) && self.search.on() {
            self.clear_search();
        }
    }

    fn file_keys(&mut self, press: &impl Fn(K, Modifiers) -> bool) {
        let plain = |k: K| press(k, Modifiers::NONE);
        for (k, step) in
            [(K::ArrowDown, 1), (K::J, 1), (K::ArrowUp, -1), (K::K, -1), (K::Home, isize::MIN), (K::End, isize::MAX)]
        {
            if plain(k) {
                self.move_file(step);
            }
        }
        for (k, by) in [(K::PageDown, 0.9), (K::PageUp, -0.9)] {
            if plain(k)
                && let Some(o) = &mut self.open
            {
                o.page = by;
            }
        }
        if press(K::N, Modifiers::SHIFT) {
            self.move_hunk(-1);
        } else if plain(K::N) {
            self.move_hunk(1);
        }
        if plain(K::Escape) || plain(K::ArrowLeft) {
            self.open = None;
            self.focus = Focus::Graph;
            return;
        }
        let Some(FileKey::Work { path, staged }) = self.open.as_ref().map(|o| o.key.clone()) else { return };
        if plain(K::Space) {
            self.toggle_file(&path, staged);
        }
        if plain(K::H)
            && let Some(i) = self.open.as_ref().map(|o| o.hunk)
        {
            self.toggle_hunk(i);
        }
    }

    fn action_keys(&mut self, press: &impl Fn(K, Modifiers) -> bool) {
        let plain = |k: K| press(k, Modifiers::NONE);
        if press(K::P, Modifiers::SHIFT) {
            self.push();
        } else if plain(K::P) {
            self.pull();
        }
        if plain(K::F) {
            self.run(crate::actions::Act::Fetch);
        }
        if plain(K::O) {
            self.ask_pick(PickFor::Checkout);
        }
        if plain(K::M) {
            self.ask_pick(PickFor::Merge);
        }
        if plain(K::R) {
            self.ask_pick(PickFor::Rebase);
        }
        if plain(K::S) {
            self.ask_stash();
        }
        let head = self.repo.as_ref().and_then(|r| r.state.head.clone());
        if plain(K::G)
            && let Some(h) = &head
        {
            self.go_to(h);
        }
        let commit = self.selected_commit().map(|c| c.sha.clone());
        if plain(K::B)
            && let Some(at) = commit.clone().or(head)
        {
            self.ask_branch(&at);
        }
        if plain(K::Y)
            && let Some(sha) = commit
        {
            self.ask_cherry_pick(&sha);
        }
        if self.repo.as_ref().is_some_and(|r| r.wip) {
            if plain(K::W) {
                self.select(Sel::Wip);
                self.reveal = true;
            }
            if plain(K::C) {
                self.select(Sel::Wip);
                self.focus_message = true;
            }
        }
        if self.sel == Some(Sel::Wip) {
            if press(K::A, Modifiers::SHIFT) {
                self.toggle_all(true);
            } else if plain(K::A) {
                self.toggle_all(false);
            }
        }
    }

    /// The hint bar for what the keys do now.
    pub fn key_hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.repo.is_none() {
            return vec![("Ctrl O", "Open a repository")];
        }
        let mut v = Vec::new();
        match (self.focus, &self.open) {
            (Focus::Files, Some(o)) => {
                v.extend([("Esc", "Graph"), ("\u{2191}\u{2193}", "File"), ("n", "Next hunk")]);
                if let FileKey::Work { path, staged } = &o.key {
                    let kind = self.repo.as_ref().and_then(|r| r.state.changes.iter().find(|c| c.path == *path));
                    let whole = kind.is_some_and(|c| c.unstaged == Some(Kind::Conflict));
                    v.push(("Space", if *staged { "Unstage file" } else { "Stage file" }));
                    if !whole {
                        v.push(("h", if *staged { "Unstage hunk" } else { "Stage hunk" }));
                    }
                }
            }
            _ => v.extend([("\u{2191}\u{2193}", "Move"), ("Enter", "Files"), ("/", "Search")]),
        }
        if self.sel == Some(Sel::Wip) {
            v.extend([("a", "Stage all"), ("c", "Message"), ("Ctrl Enter", "Commit")]);
        } else if self.focus == Focus::Graph {
            v.extend([("b", "Branch"), ("y", "Cherry-pick")]);
        }
        v.extend([("o", "Check out"), ("m", "Merge"), ("r", "Rebase"), ("s", "Stash")]);
        v.extend([("f", "Fetch"), ("p", "Pull"), ("Shift P", "Push"), ("?", "Keys")]);
        v
    }
}
