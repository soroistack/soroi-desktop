//! The local copy: ~/.local/share/soroi-split/state.json. It holds the rows from the last pulls,
//! the pull cursor and the writes that wait for the server. It lets the app open fast and work offline.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{Mutation, Rows};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// "server\nworkspace\nemail" of the account this copy belongs to.
    #[serde(default)]
    pub owner: String,
    /// Names this install in `sync.push`, so the server knows a resent write.
    #[serde(default)]
    pub client_id: String,
    /// The signed-in user's id, from the members list, for groups made before any pull shows it.
    #[serde(default)]
    pub me: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub rows: Rows,
    #[serde(default)]
    pub queue: Vec<Mutation>,
}

impl State {
    pub fn fresh(owner: &str) -> State {
        State { owner: owner.to_string(), client_id: format!("desktop-{}", crate::ids::uuid()), ..State::default() }
    }
}

pub fn default_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-split"))
}

pub struct Store {
    dir: Option<PathBuf>,
}

impl Store {
    /// No folder keeps everything in memory (demo and screenshots).
    pub fn new(dir: Option<PathBuf>) -> Store {
        Store { dir }
    }

    pub fn load(&self, owner: &str) -> State {
        let Some(dir) = &self.dir else { return State::fresh(owner) };
        let text = std::fs::read_to_string(dir.join("state.json")).unwrap_or_default();
        match serde_json::from_str::<State>(&text) {
            // Another account's copy is not ours to show or send.
            Ok(s) if s.owner == owner && !s.client_id.is_empty() => s,
            Ok(_) => State::fresh(owner),
            Err(e) => {
                if !text.is_empty() {
                    eprintln!("soroi-split: cannot read the local copy, starting fresh: {e}");
                }
                State::fresh(owner)
            }
        }
    }

    /// Writes a temp file and renames it, so a crash never leaves half a file.
    pub fn save(&self, state: &State) -> Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(state).map_err(|e| e.to_string())?;
        let tmp = dir.join("state.json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("Cannot save the local copy: {e}"))?;
        std::fs::rename(&tmp, dir.join("state.json")).map_err(|e| format!("Cannot save the local copy: {e}"))
    }

    pub fn clear(&self) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_file(dir.join("state.json"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{rent, rows};

    #[test]
    fn keeps_the_copy_per_account() {
        let dir = std::env::temp_dir().join(format!("soroi-split-test-{}", crate::ids::random_u64()));
        let store = Store::new(Some(dir.clone()));
        let mut state = State::fresh("a");
        state.cursor = Some("c".into());
        state.rows = rows();
        state.queue = vec![Mutation::save(&rent("e", 100))];
        store.save(&state).unwrap();
        assert_eq!(store.load("a"), state);
        let other = store.load("b");
        assert!(other.rows.groups.is_empty());
        assert_ne!(other.client_id, state.client_id);
        let _ = std::fs::remove_dir_all(dir);
    }
}
