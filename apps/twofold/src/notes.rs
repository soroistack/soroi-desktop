//! What the person thinks of each change. It stays on this computer, and an AI agent reads it with `twofold --notes`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::review::{Review, Side};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Verdict {
    #[default]
    Open,
    Good,
    /// With what is wrong.
    Fix(String),
}

/// The verdicts of one review. They belong to the title of a change, so they stay when the file gets more changes.
#[derive(Default)]
pub struct Notes {
    file: Option<PathBuf>,
    json: Map<String, Value>,
}

/// A review that was open before.
pub struct Recent {
    pub file: PathBuf,
    pub title: String,
    pub changes: usize,
    pub judged: usize,
    opened: u64,
}

fn folder() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("twofold").join("reviews"))
}

/// The path of the review as a file name.
fn file_for(review: &Path) -> Option<PathBuf> {
    let name: String = review.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    // A file name has 255 bytes at most, and the end of a path says more than its start.
    let start = name.char_indices().rev().map(|(at, _)| at).find(|at| name.len() - at > 200).unwrap_or(0);
    Some(folder()?.join(format!("{}.json", name[start..].trim_start_matches('-'))))
}

impl Notes {
    pub fn load(review: &Review) -> Notes {
        // Two pictures from the command line have no file that could open again.
        let file = file_for(&review.file).filter(|_| review.file.is_file());
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        Notes { file, json: serde_json::from_str(&text).unwrap_or_default() }
    }

    pub fn of(&self, title: &str) -> Verdict {
        match &self.json.get("changes").unwrap_or(&Value::Null)[title] {
            Value::Bool(true) => Verdict::Good,
            Value::String(note) => Verdict::Fix(note.clone()),
            _ => Verdict::Open,
        }
    }

    pub fn set(&mut self, review: &Review, title: &str, verdict: Verdict) {
        let changes = self.json.entry("changes").or_insert_with(|| json!({}));
        let value = match verdict {
            Verdict::Open => Value::Null,
            Verdict::Good => true.into(),
            Verdict::Fix(note) => note.into(),
        };
        if let Some(changes) = changes.as_object_mut() {
            changes.insert(title.into(), value);
        }
        self.save(review);
    }

    /// Also puts the review on top of the list of the start page.
    pub fn save(&mut self, review: &Review) {
        let Some(file) = &self.file else { return };
        let judged = review.changes.iter().filter(|c| self.of(&c.title) != Verdict::Open).count();
        self.json.insert("file".into(), json!(review.file));
        self.json.insert("title".into(), json!(review.title));
        self.json.insert("count".into(), json!([review.changes.len(), judged]));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        self.json.insert("opened".into(), json!(now.as_secs()));
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(file, Value::Object(self.json.clone()).to_string())) {
            eprintln!("twofold: cannot save {}: {e}", file.display());
        }
    }

    /// The verdicts as text for an AI agent.
    pub fn as_text(&self, review: &Review) -> String {
        let mut out = format!("Review of \"{}\" ({})\n", review.title, review.file.display());
        let line = |c: &crate::review::Change, word: &str| {
            let shown = c.sides[Side::After as usize].as_ref().or(c.sides[0].as_ref()).map(|v| v.address());
            format!("\n- {word}: {}{}", c.title, shown.map(|s| format!(" ({s})")).unwrap_or_default())
        };
        for change in &review.changes {
            if let Verdict::Fix(note) = self.of(&change.title) {
                out += &line(change, "Needs work");
                for part in note.lines() {
                    out += &format!("\n  {part}");
                }
            }
        }
        for (verdict, word) in [(Verdict::Good, "Looks good"), (Verdict::Open, "Not looked at yet")] {
            for change in review.changes.iter().filter(|c| self.of(&c.title) == verdict) {
                out += &line(change, word);
            }
        }
        out
    }
}

/// The newest first. Reviews whose file is gone are left out.
pub fn recent() -> Vec<Recent> {
    let files = folder().and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten();
    let read = |entry: std::fs::DirEntry| {
        let json: Value = serde_json::from_str(&std::fs::read_to_string(entry.path()).ok()?).ok()?;
        let file = PathBuf::from(json["file"].as_str()?);
        let count = |at: usize| json["count"][at].as_u64().unwrap_or_default() as usize;
        file.is_file().then(|| Recent {
            title: json["title"].as_str().unwrap_or_default().into(),
            changes: count(0),
            judged: count(1),
            opened: json["opened"].as_u64().unwrap_or_default(),
            file,
        })
    };
    let mut all: Vec<Recent> = files.filter_map(read).collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.opened));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_reads_what_needs_work_first() {
        let review = Review::of_two("http://localhost:1", "http://localhost:2", false).unwrap();
        let mut review = review;
        let first = review.changes.remove(0);
        for title in ["Menu", "Footer", "Search"] {
            review.changes.push(crate::review::Change {
                title: title.into(),
                sides: first.sides.clone(),
                checks: vec![],
                description: String::new(),
                design: None,
                width: None,
            });
        }
        let mut notes = Notes::default();
        notes.set(&review, "Menu", Verdict::Good);
        notes.set(&review, "Search", Verdict::Fix("Too wide\non a phone".into()));
        let text = notes.as_text(&review);
        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s} is not in {text}"));
        assert!(at("Needs work: Search (http://localhost:2)\n  Too wide\n  on a phone") < at("Looks good: Menu"));
        assert!(at("Looks good: Menu") < at("Not looked at yet: Footer"));
        notes.set(&review, "Menu", Verdict::Open);
        assert_eq!(notes.of("Menu"), Verdict::Open);
    }
}
