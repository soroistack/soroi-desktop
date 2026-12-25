//! Torrents whose files were deleted from disk. The session creates deleted files again and downloads them
//! from zero, so these torrents wait here, outside the session, until the user downloads them again.

use std::path::{Path, PathBuf};

use anyhow::Context;
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, Session};
use serde_json::{Value, json};

use crate::model::{File, State, Torrent};

pub struct Missing {
    pub id: usize,
    pub hash: String,
    pub only_files: Option<Vec<usize>>,
    /// The files came back, and the session got the torrent once.
    pub tried: bool,
    folder: PathBuf,
    bytes: Vec<u8>,
    name: String,
    /// Index, path and length of each file.
    files: Vec<(usize, PathBuf, u64)>,
}

/// An unreadable path is not gone: only a clear "not found" counts.
pub fn gone(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

fn dir(state: &Path) -> PathBuf {
    state.join("missing")
}

impl Missing {
    fn new(id: usize, folder: PathBuf, only_files: Option<Vec<usize>>, bytes: Vec<u8>) -> anyhow::Result<Missing> {
        let meta = librqbit::torrent_from_bytes(&bytes)?;
        let hash = meta.info_hash.as_string();
        let info = meta.info.data.validate()?;
        let name = info.name().map_or_else(|| hash.clone(), |n| n.into_owned());
        let files = info.iter_file_details().enumerate().filter(|(_, f)| !f.attrs().padding);
        let files = files.map(|(i, f)| (i, f.filename.to_pathbuf(), f.len)).collect();
        Ok(Missing { id, hash, only_files, tried: false, folder, bytes, name, files })
    }

    fn read(json: &Path) -> anyhow::Result<Missing> {
        let v: Value = serde_json::from_slice(&std::fs::read(json)?)?;
        let id = v["id"].as_u64().context("no id")? as usize;
        Missing::from_json(id, &v["folder"], &v["only_files"], &json.with_extension("torrent"))
    }

    fn from_json(id: usize, folder: &Value, only_files: &Value, torrent: &Path) -> anyhow::Result<Missing> {
        let folder = PathBuf::from(folder.as_str().context("no folder")?);
        Missing::new(id, folder, serde_json::from_value(only_files.clone())?, std::fs::read(torrent)?)
    }

    pub fn save(&self, state: &Path) -> anyhow::Result<()> {
        let dir = dir(state);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{}.torrent", self.hash)), &self.bytes)?;
        let v = json!({ "id": self.id, "folder": self.folder, "only_files": self.only_files });
        std::fs::write(dir.join(format!("{}.json", self.hash)), v.to_string())?;
        Ok(())
    }

    pub fn forget(&self, state: &Path) {
        for ext in ["json", "torrent"] {
            let _ = std::fs::remove_file(dir(state).join(format!("{}.{ext}", self.hash)));
        }
    }

    pub fn any_gone(&self) -> bool {
        self.torrent().files.iter().any(|f| f.missing)
    }

    /// The torrent as the window shows it.
    pub fn torrent(&self) -> Torrent {
        let files: Vec<File> = self
            .files
            .iter()
            .map(|(idx, path, len)| {
                let selected = self.only_files.as_ref().is_none_or(|o| o.contains(idx));
                File {
                    idx: *idx,
                    path: path.to_string_lossy().replace('\\', "/"),
                    len: *len,
                    done: 0,
                    selected,
                    missing: selected && gone(&self.folder.join(path)),
                }
            })
            .collect();
        Torrent {
            id: self.id,
            hash: self.hash.clone(),
            name: self.name.clone(),
            state: State::Missing,
            error: None,
            done: 0,
            total: files.iter().filter(|f| f.selected).map(|f| f.len).sum(),
            uploaded: 0,
            down: 0.0,
            up: 0.0,
            peers: 0,
            seeds: 0,
            folder: self.folder.clone(),
            files,
        }
    }

    /// Gives the torrent back to the session, which checks the files on disk and creates the deleted ones.
    pub async fn restore(&self, session: &std::sync::Arc<Session>, paused: bool) -> anyhow::Result<()> {
        let opts = AddTorrentOptions {
            paused,
            only_files: self.only_files.clone(),
            overwrite: true,
            output_folder: Some(self.folder.to_str().context("the folder name is not UTF-8")?.to_string()),
            preferred_id: Some(self.id),
            ..Default::default()
        };
        session.add_torrent(AddTorrent::from_bytes(self.bytes.clone()), Some(opts)).await?;
        Ok(())
    }

    /// Deletes the files that are left, and the folders that are empty then.
    pub fn delete_files(&self, downloads: &Path) {
        for (_, path, _) in &self.files {
            let path = self.folder.join(path);
            let _ = std::fs::remove_file(&path);
            for parent in path.ancestors().skip(1).take_while(|p| p.starts_with(&self.folder) && *p != downloads) {
                if std::fs::remove_dir(parent).is_err() {
                    break;
                }
            }
        }
    }
}

/// Takes a torrent with deleted files out of the session.
pub async fn take(session: &Session, state: &Path, id: usize) -> anyhow::Result<Missing> {
    let h = session.get(TorrentIdOrHash::Id(id)).context("the torrent is gone")?;
    let bytes = h.with_metadata(|m| m.torrent_bytes.to_vec())?;
    let m = Missing::new(id, h.output_folder().to_path_buf(), h.only_files(), bytes)?;
    m.save(state)?;
    session.delete(TorrentIdOrHash::Id(id), false).await?;
    Ok(m)
}

/// Reads the saved list. Call it before the session starts, because the session creates deleted files at once.
pub fn load(state: &Path) -> Vec<Missing> {
    let _ = take_from_saved_session(state);
    let entries = std::fs::read_dir(dir(state)).into_iter().flatten().flatten().map(|e| e.path());
    entries.filter(|p| p.extension().is_some_and(|e| e == "json")).filter_map(|p| Missing::read(&p).ok()).collect()
}

/// Moves the torrents whose files were deleted while Swarm was closed out of librqbit's `session.json`.
fn take_from_saved_session(state: &Path) -> anyhow::Result<()> {
    let dir = state.join("session");
    let path = dir.join("session.json");
    let mut db: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let torrents = db["torrents"].as_object_mut().context("no torrents")?;
    let mut taken = Vec::new();
    for (key, t) in torrents.iter() {
        let (Ok(id), Some(hash)) = (key.parse(), t["info_hash"].as_str()) else { continue };
        let torrent = dir.join(format!("{hash}.torrent"));
        let Ok(m) = Missing::from_json(id, &t["output_folder"], &t["only_files"], &torrent) else { continue };
        if m.any_gone() {
            m.save(state)?;
            taken.push(m);
        }
    }
    if taken.is_empty() {
        return Ok(());
    }
    for m in &taken {
        torrents.remove(&m.id.to_string());
    }
    let tmp = dir.join("session.json.tmp");
    std::fs::write(&tmp, db.to_string())?;
    std::fs::rename(&tmp, &path)?;
    for m in &taken {
        for ext in ["torrent", "bitv"] {
            let _ = std::fs::remove_file(dir.join(format!("{}.{ext}", m.hash)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use librqbit::spawn_utils::BlockingSpawner;
    use librqbit::{CreateTorrentOptions, SessionOptions, SessionPersistenceConfig, create_torrent};

    use super::*;

    async fn session(state: &Path) -> Arc<Session> {
        let persistence = Some(SessionPersistenceConfig::Json { folder: Some(state.join("session")) });
        let opts = SessionOptions { fastresume: true, persistence, dht: None, ..Default::default() };
        Session::new_with_opts(state.join("downloads"), opts).await.unwrap()
    }

    #[test]
    fn deleted_files_wait_for_the_user() {
        let state = std::env::temp_dir().join(format!("swarm-missing-{}", std::process::id()));
        let show = state.join("show");
        std::fs::create_dir_all(&show).unwrap();
        let (a, b) = (show.join("a.mkv"), show.join("b.mkv"));
        std::fs::write(&a, vec![1; 100_000]).unwrap();
        std::fs::write(&b, vec![2; 100_000]).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(async {
            let opts = CreateTorrentOptions { piece_length: Some(16384), ..Default::default() };
            let bytes = create_torrent(&show, opts, &BlockingSpawner::new(1)).await.unwrap().as_bytes().unwrap();
            let s = session(&state).await;
            Missing::new(7, show.clone(), None, bytes.to_vec()).unwrap().restore(&s, true).await.unwrap();
            s.get(TorrentIdOrHash::Id(7)).unwrap().wait_until_initialized().await.unwrap();
            assert!(load(&state).is_empty());
            s.stop().await;

            // Deleted while Swarm is closed: a new session must not create the file again.
            std::fs::remove_file(&a).unwrap();
            let list = load(&state);
            let files = list[0].torrent().files;
            assert_eq!(files.iter().filter(|f| f.missing).map(|f| f.name()).collect::<Vec<_>>(), ["a.mkv"]);
            let s = session(&state).await;
            assert_eq!(s.with_torrents(|t| t.count()), 0);
            assert!(gone(&a));

            // The user downloads it again. The other file keeps its data.
            list[0].restore(&s, true).await.unwrap();
            list[0].forget(&state);
            let h = s.get(TorrentIdOrHash::Id(7)).unwrap();
            h.wait_until_initialized().await.unwrap();
            assert!(!gone(&a) && !h.stats().finished && h.stats().progress_bytes > 80_000);

            // Deleted while Swarm runs.
            std::fs::remove_file(&b).unwrap();
            assert!(take(&s, &state, 7).await.unwrap().any_gone());
            assert_eq!(s.with_torrents(|t| t.count()), 0);
            assert_eq!(load(&state).len(), 1);
            s.stop().await;
        });
        std::fs::remove_dir_all(&state).unwrap();
    }
}
