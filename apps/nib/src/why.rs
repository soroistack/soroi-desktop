//! The diffwhy notes: why a hunk changed, from `<git-dir>/diffwhy/review.json`.

use std::collections::HashMap;
use std::ops::Range;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::buffer::Stamp;
use crate::color::Style;
use crate::editor::{Editor, Float, ListItem};
use crate::git::Hunk;
use crate::text::pos;

#[derive(Default)]
pub struct Why {
    pub hidden: bool,
    review: Value,
    stamp: Option<Stamp>,
    /// Goes up when the review changes.
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub title: String,
    pub link: Option<String>,
}

/// The fingerprints of changed lines, as the diffwhy CLI writes them.
fn signature(sign: char, lines: &[String], out: &mut Vec<String>) {
    for l in lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| l.len() >= 4 && l.chars().any(|c| c.is_ascii_alphanumeric()))
        .take(400)
    {
        let hash = Sha256::digest(l.as_bytes());
        let hex: String = hash.iter().take(5).map(|b| format!("{b:02x}")).collect();
        out.push(format!("{sign}{hex}"));
    }
}

fn range(v: &Value) -> Range<usize> {
    let (a, n) = (v[0].as_u64().unwrap_or(0) as usize, v[1].as_u64().unwrap_or(0) as usize);
    let from = if n == 0 { a } else { a.max(1) - 1 };
    from..from + n
}

fn near(a: &Range<usize>, b: &Range<usize>) -> usize {
    a.start.abs_diff(b.start)
}

/// The saved hunks that belong to a live hunk.
fn matching<'a>(saved: &'a [Value], h: &Hunk, sig: &[String]) -> Vec<&'a Value> {
    let sig_of = |v: &Value| -> Vec<String> {
        v["sig"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
    };
    if sig.is_empty() {
        let hit = |v: &&Value| {
            let b = range(&v["b"]);
            b.start < h.new.end.max(h.new.start + 1) && h.new.start < b.end.max(b.start + 1)
        };
        return saved.iter().filter(hit).collect();
    }
    let mut own = sig.to_vec();
    own.sort();
    own.dedup();
    let mut exact: Vec<&Value> = saved
        .iter()
        .filter(|v| {
            let mut s = sig_of(v);
            s.sort();
            s.dedup();
            s == own
        })
        .collect();
    if !exact.is_empty() {
        exact.sort_by_key(|v| near(&range(&v["b"]), &h.new));
        exact.truncate(1);
        return exact;
    }
    let score = |v: &Value| sig_of(v).iter().filter(|s| own.contains(s)).count();
    let scored: Vec<(usize, &Value)> = saved.iter().map(|v| (score(v), v)).filter(|s| s.0 > 0).collect();
    let best = scored.iter().map(|s| s.0).max().unwrap_or(0);
    scored.into_iter().filter(|s| s.0 * 4 >= best).map(|s| s.1).collect()
}

impl Editor {
    /// Reads the review again when the file changed.
    pub fn load_why(&mut self) {
        let Some(f) = self.repo.as_ref().map(|r| r.dir.join("diffwhy/review.json")) else { return };
        let now = crate::buffer::stamp(&f);
        if now == self.why.stamp {
            return;
        }
        self.why.stamp = now;
        self.why.version += 1;
        self.why.review =
            std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    }

    fn intent(&self, id: &Value) -> Option<&Value> {
        self.why.review["intents"].as_array()?.iter().find(|i| i["id"] == *id)
    }

    /// The notes for each hunk of a file.
    pub fn why_notes(&self, path: &str, old: &[String], new: &[String], hunks: &[Hunk]) -> HashMap<usize, Vec<Note>> {
        let mut out = HashMap::new();
        let saved = self.why.review["files"][path]["hunks"].as_array().cloned().unwrap_or_default();
        if self.why.hidden || saved.is_empty() {
            return out;
        }
        for (i, h) in hunks.iter().enumerate() {
            let mut sig = Vec::new();
            signature('-', &old[h.old.clone()], &mut sig);
            signature('+', &new[h.new.clone()], &mut sig);
            let mut notes: Vec<Note> = Vec::new();
            for v in matching(&saved, h, &sig) {
                let intent = self.intent(&v["intent"]);
                let text = v["note"].as_str().unwrap_or("").to_string();
                let link = v["ba"].as_str().or(intent.and_then(|i| i["ba"].as_str())).map(String::from);
                let title = intent.and_then(|i| i["title"].as_str()).unwrap_or("").to_string();
                let n = Note { text, title, link };
                if !n.text.is_empty() && !notes.contains(&n) {
                    notes.push(n);
                }
            }
            if !notes.is_empty() {
                out.insert(i, notes);
            }
        }
        out
    }

    fn note_here(&self) -> Option<Note> {
        let d = self.diff()?;
        let line = self.cur().line;
        let side = self.win().side?;
        let i = d.hunks.iter().position(|h| {
            let r = if side == 1 { &h.new } else { &h.old };
            r.contains(&line) || (r.is_empty() && r.start.abs_diff(line) <= 1)
        })?;
        d.notes.get(&i)?.first().cloned()
    }

    pub fn why_popup(&mut self) {
        let Some(n) = self.note_here() else { return self.say("No note for this hunk") };
        let th = self.theme;
        let mut lines = vec![(n.title, Style::fg(th.foam).with(crate::color::BOLD)), (String::new(), Style::default())];
        lines.extend(wrap(&n.text, 70).into_iter().map(|l| (l, Style::fg(th.text))));
        if let Some(l) = n.link {
            lines.push((String::new(), Style::default()));
            lines.push((l, Style::fg(th.iris)));
        }
        self.float = Some(Float { title: "Why".into(), lines, markdown: false, top: 0 });
    }

    /// All notes of the review as a list.
    pub fn why_list(&mut self) {
        self.load_why();
        let Some(root) = self.repo.as_ref().map(|r| r.root.clone()) else { return self.say("Not in a git repository") };
        let mut items = Vec::new();
        for (path, f) in self.why.review["files"].as_object().into_iter().flatten() {
            for h in f["hunks"].as_array().into_iter().flatten() {
                let title = self.intent(&h["intent"]).and_then(|i| i["title"].as_str()).unwrap_or("");
                let note = h["note"].as_str().unwrap_or("");
                let text = if title.is_empty() { note.to_string() } else { format!("{title}: {note}") };
                items.push(ListItem { path: root.join(path), at: pos(range(&h["b"]).start, 0), text, severity: 2 });
            }
        }
        self.show_list("Diff notes", items);
    }

    /// Opens the before and after page of the hunk.
    pub fn why_page(&mut self) {
        let link = self.note_here().and_then(|n| n.link).or(self.why.review["link"].as_str().map(String::from));
        match link {
            Some(l) => crate::normal::open_outside(&l),
            None => self.say("This hunk has no before and after page"),
        }
    }
}

pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for w in s.split_whitespace() {
        let line = &mut out[..];
        let last = &mut line[line.len() - 1];
        if last.is_empty() {
            last.push_str(w);
        } else if crate::grid::text_width(last) + 1 + crate::grid::text_width(w) <= width.max(20) {
            last.push(' ');
            last.push_str(w);
        } else {
            out.push(w.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_find_their_hunk_again() {
        let l = |s: &str| s.lines().map(String::from).collect::<Vec<_>>();
        let mut a = Vec::new();
        signature('+', &l("  let total = 5;\n}\nreturn total"), &mut a);
        assert_eq!(a.len(), 2);
        // The same line hashed by the CLI.
        assert_eq!(a[1].len(), 11);
        let v = |sig: &[String], line: usize| serde_json::json!({ "b": [line, 1], "a": [1, 0], "sig": sig });
        let saved = [v(&a[..1], 90), v(&a, 50), v(&a, 12)];
        let h = Hunk { old: 0..0, new: 10..13 };
        let hit = matching(&saved, &h, &a);
        assert_eq!((hit.len(), hit[0]["b"][0].as_u64()), (1, Some(12)));
        assert_eq!(matching(&saved, &h, &[a[0].clone(), "+0".into()]).len(), 3);
    }
}
