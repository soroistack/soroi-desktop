use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Checks the files already on disk.
    Checking,
    Downloading,
    Seeding,
    Paused,
    /// Finished and paused.
    Done,
    Error,
    /// Files were deleted from disk. Nothing downloads until the user asks for it.
    Missing,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Checking => "Checking",
            State::Downloading => "Downloading",
            State::Seeding => "Seeding",
            State::Paused => "Paused",
            State::Done => "Done",
            State::Error => "Error",
            State::Missing => "Files deleted",
        }
    }

    pub fn running(self) -> bool {
        matches!(self, State::Checking | State::Downloading | State::Seeding)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub idx: usize,
    /// The path inside the torrent, with `/` between folders.
    pub path: String,
    pub len: u64,
    pub done: u64,
    pub selected: bool,
    /// Selected, but deleted from disk.
    pub missing: bool,
}

impl File {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn playable(&self) -> bool {
        crate::fmt::is_media(&self.path)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Torrent {
    pub id: usize,
    pub hash: String,
    pub name: String,
    pub state: State,
    pub error: Option<String>,
    /// Bytes of the selected files that are on disk.
    pub done: u64,
    /// Bytes of the selected files.
    pub total: u64,
    pub uploaded: u64,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
    pub peers: u32,
    pub seeds: u32,
    pub folder: PathBuf,
    pub files: Vec<File>,
}

impl Torrent {
    pub fn progress(&self) -> f32 {
        if self.total == 0 { 0.0 } else { (self.done as f64 / self.total as f64) as f32 }
    }

    pub fn finished(&self) -> bool {
        self.total > 0 && self.done >= self.total
    }

    /// Seconds until done at the current speed.
    pub fn eta(&self) -> Option<u64> {
        (self.state == State::Downloading && self.down > 1.0)
            .then(|| (self.total.saturating_sub(self.done) as f64 / self.down) as u64)
    }

    /// The largest video or audio file. Play opens it.
    pub fn main_media(&self) -> Option<&File> {
        self.files.iter().filter(|f| f.playable()).max_by_key(|f| f.len)
    }

    /// The file or folder on disk that holds the download.
    pub fn content_path(&self) -> PathBuf {
        match self.files.as_slice() {
            [one] => self.folder.join(&one.path),
            _ => self.folder.clone(),
        }
    }
}

/// A magnet link or URL whose torrent info is still on the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub key: u64,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub torrents: Vec<Torrent>,
    pub pending: Vec<Pending>,
    pub down: f64,
    pub up: f64,
    /// Set when the engine could not start.
    pub error: Option<String>,
    pub ready: bool,
}
