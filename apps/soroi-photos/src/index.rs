//! What this computer sent already: per file its size, modified time, SHA-256 and state.
//! Kept in ~/.local/share/soroi-photos/index.json. A file whose size and modified time did not
//! change is not read again, so a pass over a large library only lists folders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Hashed, not on the server yet as far as this computer knows.
    Waiting,
    /// The server has it: this computer sent it, or the server had it already.
    Sent,
    /// The server refused it for good, for example a file over 8 GB. Retried only when the file changes.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub size: u64,
    pub modified: i64,
    pub sha256: String,
    pub state: State,
}

#[derive(Debug, Default, PartialEq)]
pub struct Index {
    /// The server and e-mail the states belong to. Another account starts with every state at Waiting.
    pub account: String,
    pub files: HashMap<PathBuf, Entry>,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-photos").join("index.json"))
}

impl Index {
    pub fn load(account: &str) -> Index {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let mut index = Index::parse(&text);
        if index.account != account {
            // The hashes stay valid. Only what the server has is unknown.
            for e in index.files.values_mut() {
                e.state = State::Waiting;
            }
            index.account = account.to_string();
        }
        index
    }

    fn parse(text: &str) -> Index {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Index::default() };
        let account = v["account"].as_str().unwrap_or_default().to_string();
        let files = v["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let path = PathBuf::from(row.get(0)?.as_str()?);
                let state = match row.get(4)?.as_str()? {
                    "sent" => State::Sent,
                    s => match s.strip_prefix("refused:") {
                        Some(why) => State::Refused(why.to_string()),
                        None => State::Waiting,
                    },
                };
                let entry = Entry {
                    size: row.get(1)?.as_u64()?,
                    modified: row.get(2)?.as_i64()?,
                    sha256: row.get(3)?.as_str()?.to_string(),
                    state,
                };
                Some((path, entry))
            })
            .collect();
        Index { account, files }
    }

    fn serialize(&self) -> String {
        let mut rows: Vec<_> = self
            .files
            .iter()
            .filter_map(|(p, e)| {
                let state = match &e.state {
                    State::Waiting => "waiting".to_string(),
                    State::Sent => "sent".to_string(),
                    State::Refused(why) => format!("refused:{why}"),
                };
                Some(json!([p.to_str()?, e.size, e.modified, e.sha256, state]))
            })
            .collect();
        rows.sort_by(|a, b| a[0].as_str().cmp(&b[0].as_str()));
        json!({ "version": 1, "account": self.account, "files": rows }).to_string()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path().ok_or("No data folder.")?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, self.serialize()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }

    /// The entry for a file, if its size and modified time still match.
    pub fn fresh(&self, path: &Path, size: u64, modified: i64) -> Option<&Entry> {
        self.files.get(path).filter(|e| e.size == size && e.modified == modified)
    }

    /// Forgets files that are gone from the folders. The library keeps them.
    pub fn keep_only(&mut self, seen: &std::collections::HashSet<PathBuf>) {
        self.files.retain(|p, _| seen.contains(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_round_trip() {
        let mut index = Index { account: "http://x|mari@soroi.test".into(), files: HashMap::new() };
        let entry = |state| Entry { size: 10, modified: 1_765_000_000_000, sha256: "ab".repeat(32), state };
        index.files.insert("/p/a.jpg".into(), entry(State::Sent));
        index.files.insert("/p/b.mov".into(), entry(State::Refused("bigger than 8 GB".into())));
        index.files.insert("/p/c.png".into(), entry(State::Waiting));
        assert_eq!(Index::parse(&index.serialize()), index);
        assert!(index.fresh(Path::new("/p/a.jpg"), 10, 1_765_000_000_000).is_some());
        assert!(index.fresh(Path::new("/p/a.jpg"), 11, 1_765_000_000_000).is_none());
        assert_eq!(Index::parse("not json"), Index::default());
    }
}
