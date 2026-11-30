//! Tidings' own history in ~/.local/share/tidings/history.jsonl, one notification per line.
//! The daemon appends to it. A replaced notification appends a line with the same key, and the last line wins.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::model::{Note, Urgency};

/// Older lines go when the file grows past this.
const KEEP: usize = 5000;

/// Lines in the file, counted once per run. 0 means not counted yet.
static LINES: AtomicUsize = AtomicUsize::new(0);

pub fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("tidings").join("history.jsonl"))
}

fn to_line(n: &Note) -> String {
    json!({
        "key": n.key, "id": n.id, "app": n.app, "summary": n.summary, "body": n.body,
        "urgency": n.urgency.key(), "category": n.category, "icon": n.icon,
        "stack": n.stack_tag, "urls": n.urls, "at": n.at,
    })
    .to_string()
}

fn from_line(line: &str) -> Option<Note> {
    let v: Value = serde_json::from_str(line).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let key = s("key");
    if key.is_empty() {
        return None;
    }
    Some(Note {
        key,
        id: v["id"].as_u64().unwrap_or_default() as u32,
        app: s("app"),
        summary: s("summary"),
        body: s("body"),
        urgency: Urgency::parse(&s("urgency")),
        category: s("category"),
        icon: s("icon"),
        stack_tag: s("stack"),
        urls: s("urls"),
        at: v["at"].as_i64()?,
    })
}

/// Every saved note, oldest first, without duplicates.
pub fn load() -> Vec<Note> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    parse(&text)
}

fn parse(text: &str) -> Vec<Note> {
    let all: Vec<Note> = text.lines().filter_map(from_line).collect();
    let last: HashMap<String, usize> = all.iter().enumerate().map(|(i, n)| (n.key.clone(), i)).collect();
    all.into_iter().enumerate().filter(|(i, n)| last[&n.key] == *i).map(|(_, n)| n).collect()
}

pub fn append(notes: &[Note]) -> Result<(), String> {
    if notes.is_empty() {
        return Ok(());
    }
    let p = path().ok_or("no data folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut text = String::new();
    for n in notes {
        text.push_str(&to_line(n));
        text.push('\n');
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&p).map_err(|e| e.to_string())?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    let before = LINES.load(Ordering::Relaxed);
    let lines = if before == 0 {
        std::fs::read_to_string(&p).map(|t| t.lines().count()).unwrap_or(0)
    } else {
        before + notes.len()
    };
    LINES.store(lines, Ordering::Relaxed);
    if lines > KEEP + KEEP / 10 {
        let all = load();
        let start = all.len().saturating_sub(KEEP);
        write_all(&all[start..])?;
    }
    Ok(())
}

/// Replaces the file through a temp file, so a crash never leaves half a file.
fn write_all(notes: &[Note]) -> Result<(), String> {
    let p = path().ok_or("no data folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("jsonl.tmp");
    let text: String = notes.iter().map(|n| to_line(n) + "\n").collect();
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    LINES.store(notes.len(), Ordering::Relaxed);
    Ok(())
}

pub fn remove(keys: &HashSet<String>) -> Result<(), String> {
    let kept: Vec<Note> = load().into_iter().filter(|n| !keys.contains(&n.key)).collect();
    write_all(&kept)
}

pub fn clear() -> Result<(), String> {
    write_all(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_round_trip() {
        let n = Note {
            key: "b-1-2".into(),
            id: 2,
            app: "Slack".into(),
            summary: "Hi \"you\"".into(),
            body: "line\nnext".into(),
            urgency: Urgency::Low,
            category: "im".into(),
            icon: String::new(),
            stack_tag: String::new(),
            urls: String::new(),
            at: 1_700_000_000,
        };
        let text = format!("{}\nbroken\n{}\n", to_line(&n), to_line(&n));
        assert_eq!(parse(&text), vec![n.clone()]);
        // A replacement takes the place of the first line and moves to the end.
        let other = Note { key: "x".into(), ..n.clone() };
        let newer = Note { summary: "new".into(), ..n.clone() };
        let text = [&n, &other, &newer].map(to_line).join("\n");
        assert_eq!(parse(&text), vec![other, newer]);
    }
}
