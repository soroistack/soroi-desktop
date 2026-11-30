use std::collections::BTreeMap;

use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

impl Urgency {
    pub fn parse(s: &str) -> Urgency {
        match s.to_ascii_uppercase().as_str() {
            "LOW" => Urgency::Low,
            "CRITICAL" => Urgency::Critical,
            _ => Urgency::Normal,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Urgency::Low => "LOW",
            Urgency::Normal => "NORMAL",
            Urgency::Critical => "CRITICAL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Urgency::Low => "Low",
            Urgency::Normal => "Normal",
            Urgency::Critical => "Critical",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Boot, dunst time stamp and dunst ID. It stays the same across polls and dunst restarts.
    pub key: String,
    pub dunst_id: i64,
    pub app: String,
    pub summary: String,
    /// Plain text: markup and entities are gone.
    pub body: String,
    pub urgency: Urgency,
    pub category: String,
    pub icon: String,
    pub stack_tag: String,
    pub urls: String,
    /// Unix seconds, from the first time Tidings saw it.
    pub at: i64,
    /// Dunst still has it, so it can show it again.
    pub live: bool,
}

impl Note {
    pub fn search_text(&self) -> String {
        format!("{} {} {} {}", self.app, self.summary, self.body, self.category).to_lowercase()
    }

    pub fn text(&self) -> String {
        let mut s = format!("{}: {}", self.app, self.summary);
        if !self.body.is_empty() {
            s.push('\n');
            s.push_str(&self.body);
        }
        s
    }
}

/// What dunst does with one app's notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Show,
    /// No popup, but dunst keeps it in history.
    Silent,
    /// No popup and no history.
    Block,
}

impl Rule {
    pub const ALL: [Rule; 3] = [Rule::Show, Rule::Silent, Rule::Block];

    pub fn label(self) -> &'static str {
        match self {
            Rule::Show => "Show",
            Rule::Silent => "Silent",
            Rule::Block => "Block",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Rule::Show => "Popups show and the history keeps them.",
            Rule::Silent => "No popups. They still go to the history, so you can read them here.",
            Rule::Block => "Dunst drops them. No popup and no history.",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    /// The program that owns org.freedesktop.Notifications, if any.
    pub name: String,
    pub version: String,
    pub paused: bool,
    pub displayed: u32,
    pub waiting: u32,
}

impl Server {
    pub fn is_dunst(&self) -> bool {
        self.name == "dunst"
    }
}

pub struct Snapshot {
    /// Newest first.
    pub notes: Vec<Note>,
    pub rules: BTreeMap<String, Rule>,
    pub server: Server,
    /// Why the last dunst read failed.
    pub error: Option<String>,
    pub system_theme: Option<Option<Palette>>,
}

/// One app in the filter row: its name, how many notes it has and its rule.
#[derive(Clone, Debug, PartialEq)]
pub struct AppRow {
    pub name: String,
    pub count: usize,
    pub rule: Rule,
}

impl Snapshot {
    /// Apps with notes, most notes first. Apps with a rule and no notes come last.
    pub fn apps(&self) -> Vec<AppRow> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for n in &self.notes {
            *counts.entry(n.app.as_str()).or_default() += 1;
        }
        for app in self.rules.keys() {
            counts.entry(app.as_str()).or_default();
        }
        let mut rows: Vec<AppRow> = counts
            .into_iter()
            .map(|(name, count)| AppRow {
                name: name.to_string(),
                count,
                rule: self.rules.get(name).copied().unwrap_or(Rule::Show),
            })
            .collect();
        rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        rows
    }

    pub fn rule(&self, app: &str) -> Rule {
        self.rules.get(app).copied().unwrap_or(Rule::Show)
    }
}
