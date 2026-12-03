//! Clipboard history. `beacon --clipboard-watch` records each text copy, and the clipboard page lists them.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

pub mod page;

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

use crate::items::{Accent, Action, Item, Page, Run, Visual};
use crate::search::usage;
use crate::theme::parts::Icon;

/// Older entries drop off at the end.
const MAX_ENTRIES: usize = 300;
/// Bigger copies, like a whole log file, are not kept.
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub text: String,
    /// Unix seconds of the last copy.
    pub at: u64,
}

/// Newest first.
#[derive(Default)]
pub struct History {
    pub entries: Vec<Entry>,
}

fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_dir)?.join("beacon").join("clipboard"))
}

impl History {
    pub fn load() -> History {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        History::parse(&text)
    }

    fn parse(text: &str) -> History {
        let entries = text
            .lines()
            .filter_map(|l| {
                let v: Value = serde_json::from_str(l).ok()?;
                Some(Entry { text: v.get("text")?.as_str()?.to_string(), at: v.get("at")?.as_u64()? })
            })
            .collect();
        History { entries }
    }

    fn serialize(&self) -> String {
        self.entries.iter().map(|e| json!({ "at": e.at, "text": e.text }).to_string() + "\n").collect()
    }

    /// Puts `text` on top. A copy of an older entry moves it up. Returns false when nothing changed.
    pub fn push(&mut self, text: &str, at: u64) -> bool {
        if text.trim().is_empty() || text.len() > MAX_BYTES {
            return false;
        }
        if self.entries.first().is_some_and(|e| e.text == text) {
            return false;
        }
        self.entries.retain(|e| e.text != text);
        self.entries.insert(0, Entry { text: text.to_string(), at });
        self.entries.truncate(MAX_ENTRIES);
        true
    }

    /// Writes a new file and renames it over the old one, so a reader never sees half a file.
    /// Only the owner can read it, because copied text can be private.
    fn save(&self) {
        let Some(p) = path() else { return };
        let tmp = p.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut f = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            f.write_all(self.serialize().as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("beacon: cannot save clipboard history to {}: {e}", p.display());
        }
    }
}

/// Runs `f` on the history file while no other Beacon process changes it, and saves the result.
fn update(f: impl FnOnce(&mut History) -> bool) -> History {
    let lock = path().and_then(|p| {
        std::fs::create_dir_all(p.parent()?).ok()?;
        OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(p.with_extension("lock")).ok()
    });
    if let Some(l) = &lock {
        // SAFETY: flock only takes a valid open descriptor. Closing the file releases the lock.
        unsafe { libc::flock(l.as_raw_fd(), libc::LOCK_EX) };
    }
    let mut h = History::load();
    if f(&mut h) {
        h.save();
    }
    h
}

pub fn delete(text: &str) -> History {
    update(|h| {
        let n = h.entries.len();
        h.entries.retain(|e| e.text != text);
        h.entries.len() != n
    })
}

pub fn clear() -> History {
    update(|h| {
        let had = !h.entries.is_empty();
        h.entries.clear();
        had
    })
}

/// `beacon --clipboard-store`: wl-paste runs it on each copy with the text on stdin.
pub fn store() -> Result<(), String> {
    // Password managers mark their copies as sensitive. Those, and an empty clipboard, are not kept.
    if std::env::var("CLIPBOARD_STATE").is_ok_and(|s| s != "data") {
        return Ok(());
    }
    let mut buf = Vec::new();
    std::io::stdin().take(MAX_BYTES as u64 + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let Ok(text) = String::from_utf8(buf) else { return Ok(()) };
    update(|h| h.push(&text, usage::now()));
    Ok(())
}

/// macOS: checks the pasteboard's change count twice a second. Copies that password managers
/// mark as concealed or transient are not kept, as the nspasteboard.org convention asks.
#[cfg(target_os = "macos")]
pub fn watch() -> Result<(), String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    let _single = single_watcher()?;
    let skip = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"];
    let mut last = -1;
    loop {
        let pb = NSPasteboard::generalPasteboard();
        let count = pb.changeCount();
        if count != last {
            last = count;
            let secret = pb.types().is_some_and(|t| t.iter().any(|ty| skip.contains(&ty.to_string().as_str())));
            // SAFETY: NSPasteboardTypeString is a constant AppKit defines.
            let text = unsafe { pb.stringForType(NSPasteboardTypeString) }.map(|s: objc2::rc::Retained<NSString>| s.to_string());
            if let Some(text) = text.filter(|t| !secret && !t.is_empty() && t.len() <= MAX_BYTES) {
                update(|h| h.push(&text, usage::now()));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// `beacon --clipboard-watch`: records copies until the session ends. Start it once at login.
#[cfg(not(target_os = "macos"))]
pub fn watch() -> Result<(), String> {
    let _single = single_watcher()?;
    // argv[0] stays valid when an update replaces the binary. The current_exe path then points to a deleted file.
    let me = std::env::args().next().unwrap_or_else(|| "beacon".into());
    let status = Command::new("wl-paste")
        .args(["--type", "text", "--watch", &me, "--clipboard-store"])
        .status()
        .map_err(|e| format!("wl-paste: {e}. Install wl-clipboard."))?;
    if status.success() { Ok(()) } else { Err(format!("wl-paste stopped: {status}")) }
}

/// Holds a lock for as long as the watcher runs, so a second watcher does not record each copy twice.
fn single_watcher() -> Result<File, String> {
    let p = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("beacon-clipboard.lock");
    let f =
        OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(&p).map_err(|e| e.to_string())?;
    // SAFETY: flock only takes a valid open descriptor.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("the clipboard watcher already runs".into());
    }
    Ok(f)
}

pub fn item() -> Item {
    Item {
        id: "clipboard:history".into(),
        title: "Clipboard History".into(),
        subtitle: "Beacon".into(),
        keywords: ["clipboard", "paste", "copied", "history"].map(String::from).to_vec(),
        visual: Visual::Glyph(Icon::Clipboard, Accent::Gold),
        kind: "Command",
        actions: vec![Action::new("Clipboard History", Icon::Clipboard, Run::Page(Page::Clipboard)).hint("Enter")],
    }
}

/// What Ctrl+K lists for an entry.
pub fn actions(e: &Entry) -> Vec<Action> {
    vec![
        Action::new("Copy", Icon::Copy, Run::Copy(e.text.clone())).hint("Enter"),
        Action::new("Delete Entry", Icon::X, Run::DeleteClip(e.text.clone())).hint("Ctrl D"),
        Action::new(
            "Clear History",
            Icon::X,
            Run::Confirm {
                title: "Clear the clipboard history?".into(),
                body: "Beacon forgets every copied text. The current clipboard stays.".into(),
                verb: "Clear".into(),
                run: Box::new(Run::ClearClipboard),
            },
        )
        .hint("Ctrl Shift D"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_round_trips() {
        let mut h = History::default();
        h.push("one", 1);
        h.push("two\nlines \"quoted\"", 2);
        let back = History::parse(&(h.serialize() + "broken line\n"));
        assert_eq!(back.entries, h.entries);
    }

    #[test]
    fn push_moves_repeats_up_and_skips_blanks() {
        let mut h = History::default();
        assert!(h.push("a", 1));
        assert!(h.push("b", 2));
        assert!(!h.push("b", 3));
        assert!(h.push("a", 4));
        assert!(!h.push("  \n", 5));
        assert!(!h.push(&"x".repeat(MAX_BYTES + 1), 6));
        let texts: Vec<_> = h.entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["a", "b"]);
        assert_eq!(h.entries[0].at, 4);
    }

    #[test]
    fn history_keeps_the_newest() {
        let mut h = History::default();
        for i in 0..MAX_ENTRIES + 5 {
            h.push(&i.to_string(), i as u64);
        }
        assert_eq!(h.entries.len(), MAX_ENTRIES);
        assert_eq!(h.entries[0].text, (MAX_ENTRIES + 4).to_string());
    }
}
