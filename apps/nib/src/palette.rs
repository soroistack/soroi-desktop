//! The command palette: what Nib can do, by plain names. Typed Vim commands work in the same box.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use soroi_desktop_theme::{Choice, Palette};

use crate::command::{CMDS, resolve, split_name};
use crate::editor::Editor;
use crate::key::{Input, parse_keys, pretty};
use crate::keymap::KEYS;

pub enum Run {
    /// Plays the keys, so the palette also teaches them.
    Keys(&'static str),
    /// A command as Vim has it, with other keys to show for it.
    Line(&'static str, &'static str),
    Do(&'static str, fn(&mut Editor)),
}

use Run::{Do, Keys, Line};

/// Shows only in a project with such notes.
const NOTES: &str = "Notes of the diff";

#[rustfmt::skip]
pub const COMMANDS: &[(&str, Run)] = &[
    ("Review changes, or back to the files", Keys("<leader>gv")),
    ("Open file…", Keys("<leader>sf")),
    ("Open project…", Keys("<leader>sp")),
    ("Close project", Do("", Editor::close_project)),
    ("Search text in the project…", Keys("<leader>sg")),
    ("File tree", Keys("\\")),
    ("Terminal", Keys("<leader>tt")),
    ("Compare with a commit or a branch…", Do("", |ed| ed.prompt("Commit, branch or range", "", |ed, s| ed.open_diff(&s)))),
    ("Mark the file as reviewed", Keys("<leader>r")),
    ("Comment for the agent…", Keys("<leader>a")),
    ("Copy comments for the agent", Keys("<leader>y")),
    ("Delete all comments", Do("", Editor::drop_comments)),
    ("Save", Line("write", "Ctrl+S")),
    ("Save as…", Do("", Editor::ask_name)),
    ("Save all files", Line("wall", "")),
    ("New file", Line("enew", "")),
    ("Close file", Line("bdelete", "")),
    ("Reload the file from disk", Line("edit!", "")),
    ("Recent files…", Keys("<leader>s.")),
    ("Open files…", Keys("<leader><leader>")),
    ("Copy the file path", Do("", Editor::copy_path)),
    ("Find in this file", Keys("/")),
    ("Replace in this file…", Do("", |ed| ed.start_command(':', "%s/"))),
    ("Go to line…", Do("", |ed| ed.prompt("Line", "", |ed, s| ed.command(&s)))),
    ("Search the word under the cursor", Keys("<leader>sw")),
    ("Clear search highlights", Keys("<Esc>")),
    ("Go to symbol…", Keys("<leader>ds")),
    ("Go to symbol in the project…", Keys("<leader>ws")),
    ("Go to definition", Keys("gd")),
    ("Go to type definition", Keys("grt")),
    ("Go to implementation", Keys("gri")),
    ("Find references", Keys("grr")),
    ("Rename symbol…", Keys("grn")),
    ("Code action…", Keys("gra")),
    ("Show documentation", Keys("K")),
    ("Format file", Keys("<leader>f")),
    ("Comment lines on or off", Keys("gcc")),
    ("Sort lines", Line("sort", "")),
    ("Next error", Keys("]d")),
    ("All errors", Keys("<leader>q")),
    ("Next change", Keys("]c")),
    ("Change before", Keys("[c")),
    ("Show the old text of this change", Keys("<leader>gi")),
    ("Stage this change", Keys("<leader>gs")),
    ("Drop this change", Keys("<leader>gr")),
    ("Who changed this line", Keys("<leader>gb")),
    ("Who changed this file", Keys("<leader>gB")),
    ("Commit history", Keys("<leader>gc")),
    ("History of this file", Keys("<leader>gf")),
    ("Git graph", Keys("<leader>gl")),
    (NOTES, Keys("<leader>go")),
    ("Split right", Keys("<C-w>v")),
    ("Split down", Keys("<C-w>s")),
    ("Close window", Keys("<C-w>q")),
    ("Close the other windows", Keys("<C-w>o")),
    ("New tab", Line("tabnew", "")),
    ("Close tab", Line("tabclose", "")),
    ("Theme…", Do("", Editor::pick_theme)),
    ("Bigger text", Do("Ctrl++", |ed| ed.resize_text(1.0))),
    ("Smaller text", Do("Ctrl+-", |ed| ed.resize_text(-1.0))),
    ("Normal text size", Do("Ctrl+0", |ed| ed.resize_text(0.0))),
    ("Wrap long lines on or off", Do("", |ed| ed.toggle("wrap"))),
    ("Relative line numbers on or off", Do("", |ed| ed.toggle("relative_numbers"))),
    ("Blame text on or off", Do("", |ed| ed.toggle("blame"))),
    ("Save automatically on or off", Do("", |ed| ed.toggle("autosave"))),
    ("Format on save on or off", Do("", |ed| ed.toggle("format_on_save"))),
    ("Crash reports on or off", Do("", |ed| ed.toggle("crash_reports"))),
    ("Send feedback…", Do("", |ed| ed.feedback = true)),
    ("Inlay hints on or off", Keys("<leader>th")),
    ("Markdown preview", Keys("<leader>tm")),
    ("Language servers", Line("LspInfo", "")),
    ("Restart language servers", Line("LspRestart", "")),
    ("Settings", Line("Settings", "")),
    ("Keys", Keys("<leader>sk")),
    ("Help", Line("help", "")),
    ("Earlier messages", Line("messages", "")),
    ("Quit", Do("Ctrl+Q", |ed| ed.quit = true)),
];

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    /// A command of the table.
    Command(usize),
    /// The text as it is typed.
    Typed,
    /// Text that finishes what is typed.
    Fill(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub text: String,
    pub note: String,
    /// The characters that fit the typed text.
    pub marks: Vec<u32>,
    pub what: What,
}

/// These do nothing without more text.
const WANTS: [&str; 13] = [
    "substitute",
    "global",
    "vglobal",
    "move",
    "copy",
    "normal",
    "set",
    "setfiletype",
    "buffer",
    "read",
    "theme",
    "edit",
    "cd",
];

/// What a typed Vim command does. `None` when the text is not one.
fn typed(text: &str) -> Option<&'static str> {
    let first = text.chars().next()?;
    if !first.is_alphabetic() {
        let at = text.find(|c: char| c.is_alphabetic());
        let name = at.map_or("", |i| split_name(&text[i..]).0);
        let known = resolve(name).and_then(|n| CMDS.iter().find(|c| c.1 == n));
        return Some(known.map_or(if text.contains('!') { "Run a shell command" } else { "Go to the line" }, |c| c.2));
    }
    let (name, _, args) = split_name(text);
    // `:close` takes no text, so "close project" is a name of the table.
    let full = resolve(name).filter(|n| if args.is_empty() { !WANTS.contains(n) } else { *n != "close" })?;
    CMDS.iter().find(|c| c.1 == full).map(|c| c.2)
}

/// The keys a command shows.
fn hint(r: &Run) -> String {
    match r {
        Keys(k) => pretty(&parse_keys(k)),
        Line(_, k) | Do(k, _) if cfg!(target_os = "macos") => k.replace("Ctrl", "Cmd"),
        Line(_, k) | Do(k, _) => k.to_string(),
    }
}

pub fn find(name: &str) -> Option<usize> {
    COMMANDS.iter().position(|c| c.0 == name)
}

impl Editor {
    pub fn palette_rows(&self, text: &str, fills: Vec<String>) -> Vec<Row> {
        let row = |i: usize, marks| Row {
            text: COMMANDS[i].0.into(),
            note: hint(&COMMANDS[i].1),
            marks,
            what: What::Command(i),
        };
        let shown = |i: usize| NOTES != COMMANDS[i].0 || self.has_notes();
        if text.is_empty() {
            // The last used ones come first.
            let used = self
                .history
                .get(&':')
                .into_iter()
                .flatten()
                .rev()
                .filter_map(|h| find(h))
                .filter(|i| shown(*i))
                .take(4);
            let mut order: Vec<usize> = used.collect();
            order.extend((0..COMMANDS.len()).filter(|i| shown(*i) && !order.contains(i)).collect::<Vec<_>>());
            return order.into_iter().map(|i| row(i, vec![])).collect();
        }
        let mut out = Vec::new();
        if let Some(does) = typed(text) {
            out.push(Row { text: text.into(), note: does.into(), marks: vec![], what: What::Typed });
        }
        out.extend(fills.into_iter().map(|f| Row {
            text: f.clone(),
            note: String::new(),
            marks: vec![],
            what: What::Fill(f),
        }));
        let p = Pattern::parse(text, CaseMatching::Ignore, Normalization::Smart);
        let mut m = Matcher::new(Config::DEFAULT);
        let mut chars = Vec::new();
        let start = text.to_lowercase();
        let mut hits = Vec::new();
        for (i, c) in COMMANDS.iter().enumerate().filter(|c| shown(c.0)) {
            let mut marks = Vec::new();
            if let Some(s) = p.indices(Utf32Str::new(c.0, &mut chars), &mut m, &mut marks) {
                marks.sort_unstable();
                marks.dedup();
                hits.push((!c.0.to_lowercase().starts_with(&start), std::cmp::Reverse(s), i, marks));
            }
        }
        hits.sort();
        out.extend(hits.into_iter().map(|(_, _, i, marks)| row(i, marks)));
        out
    }

    /// Runs a command of the table. `lines` is the selection it was opened with.
    pub fn run_command(&mut self, i: usize, lines: &str) {
        match COMMANDS[i].1 {
            Keys(k) => {
                let keys = parse_keys(k);
                let selection = !lines.is_empty() && KEYS.iter().any(|e| e.modes.contains('v') && e.keys == keys);
                let all = if selection { parse_keys("gv").into_iter().chain(keys).collect() } else { keys };
                self.feed(&all.into_iter().map(Input::Key).collect::<Vec<_>>());
            }
            Line(l, _) => self.vim_command(&format!("{lines}{l}")),
            Do(_, f) => f(self),
        }
    }

    pub fn pick_theme(&mut self) {
        let all: Vec<Choice> = [Choice::System].into_iter().chain(Palette::ALL.map(Choice::Fixed)).collect();
        let now = self.settings.theme;
        let row = |c: &Choice| {
            let name = if let Choice::Fixed(p) = c { p.label() } else { "Like the desktop" };
            crate::picker::Item {
                text: name.into(),
                note: if *c == now { "in use".into() } else { String::new() },
                ..Default::default()
            }
        };
        self.choose("Theme", all.iter().map(row).collect(), move |ed, i| ed.keep_setting("theme", all[i].key()));
    }

    /// Turns a setting on or off and keeps it for the next start.
    pub fn toggle(&mut self, name: &'static str) {
        let s = &self.settings;
        let on = match name {
            "wrap" => s.wrap,
            "relative_numbers" => s.relative_numbers,
            "blame" => s.blame,
            "autosave" => s.autosave,
            "crash_reports" => s.crash_reports,
            _ => s.format_on_save,
        };
        self.keep_setting(name, if on { "off" } else { "on" });
    }

    /// Makes the text bigger or smaller. Zero gives the normal size.
    pub fn resize_text(&mut self, by: f32) {
        let new = if by == 0.0 { 14.0 } else { self.settings.font_size + by };
        self.keep_setting("font_size", &new.clamp(8.0, 40.0).to_string());
    }

    fn keep_setting(&mut self, name: &str, value: &str) {
        match crate::settings::store(name, value) {
            Ok(()) => self.reload_settings(),
            Err(e) => self.error(format!("Cannot write the settings: {e}")),
        }
    }

    pub fn copy_path(&mut self) {
        let Some(p) = self.buf().path.clone() else { return self.say("This text has no file") };
        let text = self.short_path(&p);
        self.say(format!("Copied {text}"));
        self.regs.yank(Some('+'), crate::register::Reg { text, shape: crate::register::Shape::Chars });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Parsed, parse};

    #[test]
    fn every_command_of_the_table_runs() {
        for (name, run) in COMMANDS {
            match run {
                Keys(k) => {
                    assert!(matches!(parse(&parse_keys(k), 'n'), Parsed::Cmd(_)) || *k == "\\", "{name}: {k}")
                }
                Line(l, _) => assert!(resolve(split_name(l).0).is_some(), "{name}: {l}"),
                Do(..) => {}
            }
        }
    }

    #[test]
    fn vim_commands_stay_and_words_find_commands() {
        assert_eq!(typed("42"), Some("Go to the line"));
        assert!(typed("%s/a/b/").is_some_and(|t| t.starts_with("Replace")));
        assert!(typed("w").is_some() && typed("e main.rs").is_some());
        assert_eq!(typed("split r"), Some("Split the window"));
        assert_eq!((typed("theme"), typed("bigger")), (None, None));
        assert_eq!((typed("close"), typed("close pro")), (Some("Close the window"), None));
    }
}
