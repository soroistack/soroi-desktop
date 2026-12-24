//! The torrent session. It runs librqbit on its own tokio runtime and talks to the window through channels.

use std::collections::{HashMap, HashSet};
use std::net::Ipv6Addr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::{DhtPersistenceConfig, Id20};
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListenerOptions, ManagedTorrent, Session,
    SessionOptions, SessionPersistenceConfig, TorrentStatsState,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::AbortHandle;

use crate::fmt;
use crate::missing::{self, Missing};
use crate::model::{File, Pending, Snapshot, State, Torrent};

pub enum Cmd {
    /// A magnet link, info hash or torrent URL. `play` streams the main video once the info is in.
    Add {
        link: String,
        play: bool,
    },
    AddFile(PathBuf),
    CancelPending(u64),
    Pause(usize),
    Resume(usize),
    Remove {
        id: usize,
        files: bool,
    },
    Files {
        id: usize,
        selected: Vec<usize>,
    },
    Limits {
        down: u32,
        up: u32,
    },
    SeedRatio(f32),
    Stream {
        id: usize,
        file: usize,
    },
    Shutdown,
}

pub enum Event {
    Snapshot(Snapshot),
    Added(String),
    Failed { title: String, detail: String },
    Play { url: String, title: String },
    Stopped,
}

pub struct Config {
    pub folder: PathBuf,
    pub port: u16,
    pub down: u32,
    pub up: u32,
    pub seed_ratio: f32,
}

pub fn state_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("swarm")
}

pub fn spawn(ctx: egui::Context, cfg: Config) -> (Receiver<Event>, UnboundedSender<Cmd>) {
    let (ev_tx, ev_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let self_tx = cmd_tx.clone();
    std::thread::Builder::new()
        .name("swarm-engine".into())
        .spawn(move || {
            let out = Out { tx: ev_tx, ctx };
            let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
                Ok(rt) => rt,
                Err(e) => return out.send(Event::Snapshot(failed(format!("cannot start: {e}")))),
            };
            rt.block_on(run(out, cfg, cmd_rx, self_tx));
        })
        .expect("spawn engine thread");
    (ev_rx, cmd_tx)
}

#[derive(Clone)]
struct Out {
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    fn fail(&self, title: &str, detail: impl ToString) {
        self.send(Event::Failed { title: title.into(), detail: detail.to_string() });
    }
}

fn failed(error: String) -> Snapshot {
    Snapshot { error: Some(error), ready: true, ..Default::default() }
}

fn limit(kib: u32) -> Option<NonZeroU32> {
    NonZeroU32::new(kib.saturating_mul(1024))
}

async fn start(cfg: &Config, port: u16) -> anyhow::Result<Arc<Session>> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)?;
    let opts = SessionOptions {
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json { folder: Some(dir.join("session")) }),
        dht: Some(DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig {
                config_filename: Some(dir.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        }),
        listen: Some(ListenerOptions {
            listen_addr: (Ipv6Addr::UNSPECIFIED, port).into(),
            enable_upnp_port_forwarding: true,
            ..Default::default()
        }),
        ratelimits: LimitsConfig { download_bps: limit(cfg.down), upload_bps: limit(cfg.up) },
        ..Default::default()
    };
    Session::new_with_opts(cfg.folder.clone(), opts).await
}

type ManagedTorrentHandle = Arc<ManagedTorrent>;
type PendingMap = Arc<Mutex<HashMap<u64, (String, AbortHandle)>>>;

async fn run(out: Out, mut cfg: Config, mut rx: UnboundedReceiver<Cmd>, self_tx: UnboundedSender<Cmd>) {
    let dir = state_dir();
    let mut missing = missing::load(&dir);
    // A taken port should not stop the app. Port 0 picks a free one.
    let session = match start(&cfg, cfg.port).await {
        Ok(s) => s,
        Err(_) if cfg.port != 0 => match start(&cfg, 0).await {
            Ok(s) => s,
            Err(e) => return out.send(Event::Snapshot(failed(format!("{e:#}")))),
        },
        Err(e) => return out.send(Event::Snapshot(failed(format!("{e:#}")))),
    };
    let token = crate::stream::token(&dir);
    let stream_port = match crate::stream::serve(session.clone(), token.clone()).await {
        Ok(p) => Some(p),
        Err(e) => {
            out.fail("Streaming is off", e);
            None
        }
    };
    let pending: PendingMap = Default::default();
    let mut next_key = 0u64;
    // The session counts only its own torrents, so its next id could be the id of a missing one.
    let ids = session.with_torrents(|it| it.map(|(id, _)| id).max());
    let mut next_id = ids.max(missing.iter().map(|m| m.id).max()).map_or(0, |id| id + 1);
    // Torrents that reached the seed ratio once. A manual resume keeps them seeding.
    let mut ratio_done: HashSet<usize> = HashSet::new();
    let mut last: Option<Snapshot> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(700));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let mut kept = Vec::new();
                for mut m in std::mem::take(&mut missing) {
                    // The files are back, for example from the trash. The torrent returns paused.
                    if !m.tried && !m.any_gone() {
                        m.tried = true;
                        if let Err(e) = m.restore(&session, true).await {
                            out.fail("Cannot open the torrent again", format!("{e:#}"));
                        }
                    }
                    match Id20::from_str(&m.hash).ok().and_then(|h| session.get(TorrentIdOrHash::Hash(h))) {
                        Some(_) => m.forget(&dir),
                        None => kept.push(m),
                    }
                }
                missing = kept;
                let mut snap = snapshot(&session, &pending, &missing);
                let deleted: Vec<(usize, String)> = snap
                    .torrents
                    .iter()
                    .filter(|t| t.state != State::Missing && t.files.iter().any(|f| f.missing))
                    .map(|t| (t.id, t.name.clone()))
                    .collect();
                for (id, name) in &deleted {
                    match missing::take(&session, &dir, *id).await {
                        Ok(m) => {
                            ratio_done.remove(id);
                            missing.push(m);
                            out.fail("Files were deleted", name);
                        }
                        Err(e) => {
                            if let Some(h) = session.get(TorrentIdOrHash::Id(*id)).filter(|h| !h.is_paused()) {
                                let _ = session.pause(&h).await;
                                out.fail("Files were deleted", format!("{e:#}"));
                            }
                        }
                    }
                }
                if !deleted.is_empty() {
                    snap = snapshot(&session, &pending, &missing);
                }
                if cfg.seed_ratio > 0.0 {
                    let reached: Vec<usize> = snap
                        .torrents
                        .iter()
                        .filter(|t| t.state == State::Seeding && !ratio_done.contains(&t.id))
                        .filter(|t| t.uploaded as f64 >= cfg.seed_ratio as f64 * t.total as f64)
                        .map(|t| t.id)
                        .collect();
                    for id in reached {
                        ratio_done.insert(id);
                        if let Some(h) = session.get(TorrentIdOrHash::Id(id)) {
                            let _ = session.pause(&h).await;
                        }
                    }
                }
                if last.as_ref() != Some(&snap) {
                    last = Some(snap.clone());
                    out.send(Event::Snapshot(snap));
                }
            }
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break };
                match cmd {
                    Cmd::Add { link, play } => {
                        next_key += 1;
                        next_id += 1;
                        add(&session, &out, &pending, next_key, options(next_id - 1), link, play, self_tx.clone());
                    }
                    Cmd::AddFile(path) => match std::fs::read(&path) {
                        Ok(bytes) => {
                            next_key += 1;
                            next_id += 1;
                            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                            add_bytes(&session, &out, &pending, next_key, options(next_id - 1), name, bytes);
                        }
                        Err(e) => out.fail("Cannot read the file", e),
                    },
                    Cmd::CancelPending(key) => {
                        if let Some((_, h)) = pending.lock().unwrap().remove(&key) {
                            h.abort();
                        }
                    }
                    Cmd::Pause(id) => {
                        if let Some(h) = session.get(TorrentIdOrHash::Id(id))
                            && let Err(e) = session.pause(&h).await
                        {
                            out.fail("Cannot pause", e);
                        }
                    }
                    Cmd::Resume(id) => {
                        if let Some(m) = missing.iter().find(|m| m.id == id) {
                            if let Err(e) = m.restore(&session, false).await {
                                out.fail("Cannot download again", format!("{e:#}"));
                            }
                        } else if let Some(h) = session.get(TorrentIdOrHash::Id(id))
                            && let Err(e) = session.unpause(&h).await
                        {
                            out.fail("Cannot resume", e);
                        }
                    }
                    Cmd::Remove { id, files } => {
                        ratio_done.remove(&id);
                        if let Some(i) = missing.iter().position(|m| m.id == id) {
                            let m = missing.remove(i);
                            if files {
                                m.delete_files(&cfg.folder);
                            }
                            m.forget(&dir);
                        } else if let Err(e) = session.delete(TorrentIdOrHash::Id(id), files).await {
                            out.fail("Cannot remove", e);
                        }
                    }
                    Cmd::Files { id, selected } => {
                        if let Some(m) = missing.iter_mut().find(|m| m.id == id) {
                            m.only_files = Some(selected);
                            if let Err(e) = m.save(&dir) {
                                out.fail("Cannot change the files", e);
                            }
                        } else if let Some(h) = session.get(TorrentIdOrHash::Id(id)) {
                            let set: HashSet<usize> = selected.into_iter().collect();
                            if let Err(e) = session.update_only_files(&h, &set).await {
                                out.fail("Cannot change the files", e);
                            }
                        }
                    }
                    Cmd::Limits { down, up } => {
                        session.ratelimits.set_download_bps(limit(down));
                        session.ratelimits.set_upload_bps(limit(up));
                    }
                    Cmd::SeedRatio(r) => cfg.seed_ratio = r,
                    Cmd::Stream { id, file } => match stream_port {
                        Some(port) => {
                            if let Err(e) = prepare_stream(&session, id, file).await {
                                out.fail("Cannot stream", format!("{e:#}"));
                            } else if let Some(h) = session.get(TorrentIdOrHash::Id(id)) {
                                let path = file_path(&h, file).unwrap_or_default();
                                let name = path.rsplit('/').next().unwrap_or("video").to_string();
                                let hash = h.info_hash().as_string();
                                let url = format!("http://127.0.0.1:{port}/{token}/{hash}/{file}/{}", fmt::encode(&name));
                                out.send(Event::Play { url, title: name });
                            }
                        }
                        None => out.fail("Cannot stream", "the local stream server did not start"),
                    },
                    Cmd::Shutdown => break,
                }
                tick.reset_immediately();
            }
        }
    }
    session.stop().await;
    out.send(Event::Stopped);
}

#[allow(clippy::too_many_arguments)]
fn add(
    session: &Arc<Session>,
    out: &Out,
    pending: &PendingMap,
    key: u64,
    opts: AddTorrentOptions,
    link: String,
    play: bool,
    self_tx: UnboundedSender<Cmd>,
) {
    let name = fmt::link_name(&link);
    let (s, o, p) = (session.clone(), out.clone(), pending.clone());
    let task = tokio::spawn(async move {
        let res = s.add_torrent(AddTorrent::from_url(link), Some(opts)).await;
        p.lock().unwrap().remove(&key);
        if let Some(id) = report(&o, res)
            && play
        {
            match s.get(TorrentIdOrHash::Id(id)).and_then(|h| main_media(&h)) {
                Some(file) => {
                    let _ = self_tx.send(Cmd::Stream { id, file });
                }
                None => o.fail("Nothing to play", "this torrent has no video or audio file"),
            }
        }
    });
    pending.lock().unwrap().insert(key, (name, task.abort_handle()));
}

fn add_bytes(
    session: &Arc<Session>,
    out: &Out,
    pending: &PendingMap,
    key: u64,
    opts: AddTorrentOptions,
    name: String,
    bytes: Vec<u8>,
) {
    let (s, o, p) = (session.clone(), out.clone(), pending.clone());
    let task = tokio::spawn(async move {
        let res = s.add_torrent(AddTorrent::from_bytes(bytes), Some(opts)).await;
        p.lock().unwrap().remove(&key);
        report(&o, res);
    });
    pending.lock().unwrap().insert(key, (name, task.abort_handle()));
}

fn options(id: usize) -> AddTorrentOptions {
    // `overwrite` lets a torrent continue on files that are already on disk.
    AddTorrentOptions { overwrite: true, preferred_id: Some(id), ..Default::default() }
}

/// Tells the window how the add went. Returns the new torrent's id.
fn report(o: &Out, res: anyhow::Result<AddTorrentResponse>) -> Option<usize> {
    match res {
        Ok(AddTorrentResponse::Added(id, h)) => {
            o.send(Event::Added(h.name().unwrap_or_default()));
            Some(id)
        }
        Ok(AddTorrentResponse::AlreadyManaged(id, h)) => {
            o.fail("Already in the list", h.name().unwrap_or_default());
            Some(id)
        }
        Ok(AddTorrentResponse::ListOnly(_)) => None,
        Err(e) => {
            o.fail("Cannot add the torrent", format!("{e:#}"));
            None
        }
    }
}

fn file_path(h: &ManagedTorrentHandle, file: usize) -> Option<String> {
    h.with_metadata(|m| m.file_infos.get(file).map(|f| f.relative_filename.to_string_lossy().replace('\\', "/")))
        .ok()
        .flatten()
}

fn main_media(h: &ManagedTorrentHandle) -> Option<usize> {
    h.with_metadata(|m| {
        let files = m.file_infos.iter().enumerate();
        let media = files.filter(|(_, f)| !f.attrs.padding && fmt::is_media(&f.relative_filename.to_string_lossy()));
        media.max_by_key(|(_, f)| f.len).map(|(i, _)| i)
    })
    .ok()
    .flatten()
}

/// Resumes the torrent and selects the file, so its pieces come in.
async fn prepare_stream(session: &Arc<Session>, id: usize, file: usize) -> anyhow::Result<()> {
    let h = session.get(TorrentIdOrHash::Id(id)).ok_or_else(|| anyhow::anyhow!("the torrent is gone"))?;
    if let Some(only) = h.only_files().filter(|o| !o.contains(&file)) {
        let mut set: HashSet<usize> = only.into_iter().collect();
        set.insert(file);
        session.update_only_files(&h, &set).await?;
    }
    if h.is_paused() {
        session.unpause(&h).await?;
    }
    Ok(())
}

fn snapshot(session: &Session, pending: &PendingMap, missing: &[Missing]) -> Snapshot {
    let mut torrents: Vec<Torrent> = session.with_torrents(|it| it.map(|(id, h)| torrent(id, h)).collect());
    torrents.extend(missing.iter().map(Missing::torrent));
    torrents.sort_by_key(|t| std::cmp::Reverse(t.id));
    let mut pending: Vec<Pending> =
        pending.lock().unwrap().iter().map(|(k, (name, _))| Pending { key: *k, name: name.clone() }).collect();
    pending.sort_by_key(|p| std::cmp::Reverse(p.key));
    Snapshot {
        down: torrents.iter().map(|t| t.down).sum(),
        up: torrents.iter().map(|t| t.up).sum(),
        torrents,
        pending,
        error: None,
        ready: true,
    }
}

fn torrent(id: usize, h: &ManagedTorrentHandle) -> Torrent {
    let st = h.stats();
    let only = h.only_files();
    let folder = h.output_folder();
    let files = h
        .with_metadata(|m| {
            let infos = m.file_infos.iter().enumerate().filter(|(_, f)| !f.attrs.padding);
            infos
                .map(|(i, f)| {
                    let selected = only.as_ref().is_none_or(|o| o.contains(&i));
                    File {
                        idx: i,
                        path: f.relative_filename.to_string_lossy().replace('\\', "/"),
                        len: f.len,
                        done: st.file_progress.get(i).copied().unwrap_or(0),
                        selected,
                        missing: selected && missing::gone(&folder.join(&f.relative_filename)),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let state = match st.state {
        TorrentStatsState::Initializing { .. } => State::Checking,
        TorrentStatsState::Live if st.finished => State::Seeding,
        TorrentStatsState::Live => State::Downloading,
        TorrentStatsState::Paused if st.finished => State::Done,
        TorrentStatsState::Paused => State::Paused,
        TorrentStatsState::Error => State::Error,
    };
    const MIB: f64 = 1024.0 * 1024.0;
    let (down, up, peers, seeds) = st.live.as_ref().map_or((0.0, 0.0, 0, 0), |l| {
        let p = &l.snapshot.peer_stats;
        (l.download_speed.mbps * MIB, l.upload_speed.mbps * MIB, p.live, p.live_seeders)
    });
    Torrent {
        id,
        hash: h.info_hash().as_string(),
        name: h.name().unwrap_or_else(|| h.info_hash().as_string()),
        state,
        error: st.error.clone(),
        done: st.progress_bytes,
        total: st.total_bytes,
        uploaded: st.uploaded_bytes,
        down,
        up,
        peers,
        seeds,
        folder: folder.to_path_buf(),
        files,
    }
}
