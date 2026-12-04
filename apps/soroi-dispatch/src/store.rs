use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::model::{Column, Entry, Kind, Need, Task};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub tasks: Vec<Task>,
    /// Folders used for tasks, newest first.
    pub folders: Vec<String>,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-dispatch").join("tasks.json"))
}

pub fn load() -> Board {
    let Some(p) = path() else { return Board::default() };
    match std::fs::read_to_string(&p) {
        Ok(text) => parse(&text),
        Err(_) => Board::default(),
    }
}

/// Writes to a temp file first, so a crash never leaves half a file.
pub fn save(board: &Board) -> Result<(), String> {
    let p = path().ok_or("no data folder")?;
    write(&p, &serialize(board))
}

fn write(p: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

pub fn serialize(b: &Board) -> String {
    let tasks: Vec<Value> = b
        .tasks
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "title": t.title, "cwd": t.cwd.display().to_string(), "prompt": t.prompt,
                "session": t.session, "column": t.column.key(), "need": t.need.key(), "status": t.status,
                "created": t.created, "updated": t.updated, "cost": t.cost, "archived": t.archived,
                "log": t.log.iter().map(|e| json!([e.kind.key(), e.text])).collect::<Vec<_>>(),
            })
        })
        .collect();
    format!("{:#}\n", json!({ "version": 1, "folders": b.folders, "tasks": tasks }))
}

/// Skips what it cannot read, so a file from another version still opens.
pub fn parse(text: &str) -> Board {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Board::default() };
    let s = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let i = |o: &Value, k: &str| o.get(k).and_then(Value::as_i64).unwrap_or_default();
    let tasks = v
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| {
            let id = o.get("id")?.as_u64()?;
            let log = o
                .get("log")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let kind = Kind::from_key(e.get(0)?.as_str()?)?;
                    Some(Entry { kind, text: e.get(1)?.as_str()?.to_string() })
                })
                .collect();
            Some(Task {
                id,
                title: s(o, "title"),
                cwd: PathBuf::from(s(o, "cwd")),
                prompt: s(o, "prompt"),
                session: o.get("session").and_then(Value::as_str).map(str::to_string),
                column: Column::from_key(&s(o, "column")).unwrap_or(Column::Todo),
                need: Need::from_key(&s(o, "need")),
                status: s(o, "status"),
                log,
                created: i(o, "created"),
                updated: i(o, "updated"),
                cost: o.get("cost").and_then(Value::as_f64).unwrap_or_default(),
                archived: o.get("archived").and_then(Value::as_bool).unwrap_or_default(),
                ask: None,
            })
        })
        .collect();
    let folders = v
        .get("folders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| f.as_str().map(str::to_string))
        .collect();
    Board { tasks, folders }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut t = Task::new(7, "Fix login", PathBuf::from("/code/app"), "Fix the flaky login test");
        t.session = Some("abc".into());
        t.set(Column::NeedsYou, Need::Failed, "pnpm missing");
        t.push(Kind::You, "Fix the flaky login test");
        t.push(Kind::Tool, "Bash  pnpm test");
        t.cost = 0.25;
        let b = Board { tasks: vec![t], folders: vec!["~/code/app".into()] };
        assert_eq!(parse(&serialize(&b)), b);
        assert_eq!(parse("not json"), Board::default());
        assert_eq!(parse(r#"{"tasks":[{"title":"no id"}]}"#).tasks.len(), 0);
    }

    #[test]
    fn writes_atomically() {
        let dir = std::env::temp_dir().join(format!("dispatch-store-{}", std::process::id()));
        let p = dir.join("tasks.json");
        write(&p, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{}");
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
