//! What the root list shows. Every feature turns its data into `Item`s, and each item has actions.

use eframe::egui::Color32;

use crate::features::apps::Launch;
use crate::theme::Theme;
use crate::theme::parts::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Iris,
    Foam,
    Pine,
    Gold,
    Love,
    Rose,
}

impl Accent {
    pub fn color(self, t: &Theme) -> Color32 {
        match self {
            Accent::Iris => t.iris,
            Accent::Foam => t.foam,
            Accent::Pine => t.pine,
            Accent::Gold => t.gold,
            Accent::Love => t.love,
            Accent::Rose => t.rose,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Visual {
    /// An icon name from the desktop icon theme, or a file path. A letter tile stands in until it loads.
    App(String),
    Glyph(Icon, Accent),
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Stable id. The usage file counts launches by it.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub keywords: Vec<String>,
    pub visual: Visual,
    /// Muted label at the right edge, like "Application" or "Command".
    pub kind: &'static str,
    /// The first action runs on Enter. Ctrl+K lists all of them.
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub title: String,
    pub icon: Icon,
    pub hint: Option<&'static str>,
    pub run: Run,
}

impl Action {
    pub fn new(title: impl Into<String>, icon: Icon, run: Run) -> Action {
        Action { title: title.into(), icon, hint: None, run }
    }

    pub fn hint(mut self, hint: &'static str) -> Action {
        self.hint = Some(hint);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Theme,
    Clipboard,
    Emoji,
}

#[derive(Clone, Debug)]
pub enum Run {
    Launch(Launch),
    /// Copies the text and closes the window.
    Copy(String),
    /// Opens a URL or a path with xdg-open.
    Open(String),
    /// Runs a program with arguments, detached.
    Command(Vec<String>),
    /// Asks first in a dialog, then runs `run`.
    Confirm {
        title: String,
        body: String,
        verb: String,
        run: Box<Run>,
    },
    AskClaude(String),
    Page(Page),
    /// Removes this text from the clipboard history.
    DeleteClip(String),
    ClearClipboard,
    /// Copies the emoji, closes the window and pastes it into the app that had the focus.
    Emoji {
        /// Without a skin tone. The list of used emojis keeps this one.
        base: &'static str,
        text: String,
        paste: bool,
    },
    /// Uses this entry of `emoji::TONES` from now on.
    SkinTone(usize),
    /// Opens the "Send feedback" dialog.
    ReportBug,
    /// Turns crash reports on or off.
    CrashReports,
}
