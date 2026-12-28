use eframe::egui::{self, Id, Key as K, Modifiers};

use crate::app::{Act, App, Modal, Tab};

pub const SEARCH_ID: &str = "roundtrip-search";

pub const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Move",
        &[
            ("\u{2191} \u{2193}  J K", "Next or previous in the list"),
            ("\u{2190} \u{2192}", "Case of an endpoint, step of a flow"),
            ("/  Ctrl F", "Search"),
            ("Ctrl O", "Projects"),
            ("Ctrl E", "Servers"),
        ],
    ),
    (
        "Send",
        &[
            ("Ctrl Enter", "Send the call, or run the flow"),
            ("A", "Send every case"),
            ("Esc", "Stop"),
            ("C", "Copy as curl"),
            ("1  2  3", "Answer, headers, description"),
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
            self.modal = Some(Modal::Projects { query: String::new(), at: 0 });
            return;
        }
        if self.theme_menu && plain(K::Escape) {
            self.theme_menu = false;
        }
        if self.project.is_none() {
            return;
        }
        if press(K::E, Modifiers::COMMAND) {
            self.open_servers();
            return;
        }
        if press(K::Enter, Modifiers::COMMAND) {
            self.ask(if self.flow().is_some() { Act::Flow } else { Act::Send });
            return;
        }
        if press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        let focused = ctx.memory(|m| m.focused());
        if focused == Some(Id::unique(SEARCH_ID)) {
            if plain(K::ArrowDown) {
                self.move_row(1);
            } else if plain(K::ArrowUp) {
                self.move_row(-1);
            } else if plain(K::Escape) || plain(K::Enter) {
                if !self.query.is_empty() && self.groups().is_empty() {
                    self.query.clear();
                }
                self.list_open = false;
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
            }
            return;
        }
        if let Some(id) = focused {
            if plain(K::Escape) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            return;
        }
        if plain(K::Escape) {
            if self.running.is_some() {
                self.stop();
            } else {
                self.query.clear();
            }
        }
        if plain(K::F1) || plain(K::Questionmark) {
            self.modal = Some(Modal::Keys);
            return;
        }
        if plain(K::Slash) {
            self.focus_search = true;
            return;
        }
        for (k, step) in
            [(K::ArrowDown, 1), (K::J, 1), (K::ArrowUp, -1), (K::K, -1), (K::Home, isize::MIN), (K::End, isize::MAX)]
        {
            if plain(k) {
                self.move_row(step);
            }
        }
        for (k, step) in [(K::ArrowRight, 1), (K::ArrowLeft, -1)] {
            if plain(k) {
                if self.flow().is_some() {
                    self.move_step(step);
                } else {
                    self.move_case(step);
                }
            }
        }
        for (k, tab) in [(K::Num1, Tab::Answer), (K::Num2, Tab::Headers), (K::Num3, Tab::Described)] {
            if plain(k) {
                self.tab = tab;
            }
        }
        if plain(K::A) && self.endpoint().is_some_and(|e| !self.cases(&e).is_empty()) {
            self.ask(Act::Cases);
        }
        if plain(K::C) {
            self.copy_curl();
        }
    }

    pub fn open_servers(&mut self) {
        self.modal = Some(Modal::Servers { old: None, name: String::new(), url: String::new(), live: false });
    }
}
